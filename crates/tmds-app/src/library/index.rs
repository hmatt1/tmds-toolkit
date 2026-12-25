//! The list of what the library keeps (`docs/studio/library.md` §7.4), the same for a folder and a browser. Pure: it touches no
//! storage.
//!
//! It is ours, but it comes from outside all the same: somebody may have edited it, or a disk may have damaged it. So everything in
//! it is checked when it is read, above all [`Item::file`], which becomes the name of a file.
//!
//! No type here has `Debug`: names can be personal, and nothing may print them by accident.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use tmds_session::choices::{self, Changes, Choices};

pub use super::block_facts::BlockFacts;
pub use super::ghost::Facts;
use super::ghost::Learnt;
pub use super::pack_facts::PackFacts;
use super::store::Trouble;

pub const FORMAT: &str = "tmds-library";
/// Newer ones are left alone.
const VERSION: u64 = 1;
/// A longer list is taken for a damaged one, by older versions, too. A thousand items have 200 to 450 KB.
pub const MAX_INDEX_LEN: u64 = 4 << 20;
/// Nothing is added to a longer one.
const MAX_TO_ADD: usize = 3_500_000;
/// Whatever makes an entry longer still works up to here, above all moving things to the recycle bin: a full library must not refuse the way out of it.
const MAX_TO_CHANGE: usize = 3_900_000;
/// Things in the list, with those in the bin.
pub const MAX_ITEMS: usize = 5000;
/// Things that are kept. No more than one exported file can hold, as long as there can be only one.
pub const MAX_KEPT: usize = super::bundle::MAX_THINGS;
/// So many of these places no drive takes that is stored by itself: a library full of them must not keep out a track that somebody has built.
pub const FOR_TRACKS: usize = 50;
/// Saves that are kept or open: all of them are read at the start.
pub const MAX_SAVES: usize = 20;
/// The largest block that is kept, and all of them together, those in the bin included.
pub const MAX_BLOCK: u64 = 8 << 20;
pub const MAX_BLOCKS: u64 = 64 << 20;
/// The same of packs with the tries of trainings.
pub const MAX_PACK: u64 = tmds_sim::pack::MAX_FILE as u64;
pub const MAX_PACKS: u64 = 64 << 20;

/// [`Item::kind`] of the game. The kinds of a newer version are kept as they are, and only counted.
pub const GAME: &str = "game";
pub const SAVE: &str = "save";
pub const GHOST: &str = "ghost";
pub const MODEL: &str = "model";
pub const SCRIPT: &str = "script";
/// A track that was built here. Its name on this list is ours, and not the one that somebody has given it.
pub const TRACK: &str = "track";
/// A block of one's own, as a `.tmdsblock` (`docs/studio/own-blocks.md` 8.4).
pub const BLOCK: &str = "block";
/// The tries of a training, as a `.ghostpack` (`docs/studio/crowds.md` 2.1).
pub const PACK: &str = "pack";
/// Something that was in the storage when the list was lost, and is none of these.
pub const OTHER: &str = "other";
/// Where a ghost is from ([`Item::from`]): the person has driven it here.
pub const DRIVE: &str = "drive";
/// Somebody has added its file.
pub const FILE: &str = "file";
/// A program has made it.
pub const PROGRAM: &str = "program";
/// Somebody was asked whose it is, and wants to say that another time.
pub const ASKED: &str = "asked";

/// One of these words, if somebody else has written it.
pub fn whence(word: &str) -> Option<&'static str> {
    let all = [DRIVE, FILE, PROGRAM, ASKED];
    all.into_iter().find(|w| *w == word)
}
/// Where the list has how often somebody has begun on each track: `{ "sta/practice/0": 137 }`. Versions that do not know it leave it as it is.
const TRIES: &str = "tries";
/// Before the kind of a thing that is in the recycle bin, whatever kind that is. Older versions know no such kind, and show it nowhere.
const DELETED: &str = "deleted_";

/// How a thing has got into the bin, as it is stored.
pub mod how {
    /// By a button, or off its track.
    pub const MOVED: &str = "moved";
    pub const NOT_KEPT: &str = "not_kept";
    pub const UNDONE: &str = "undone";
    /// It was closed before its slow write came through.
    pub const CLOSED: &str = "closed";
    /// A run was kept again with other buttons.
    pub const REPLACED: &str = "replaced";
    /// The list was lost, and with it all that was known of it.
    pub const FOUND: &str = "found";
    /// A version of a save: a newer one has taken its place.
    pub const UPDATED: &str = "updated";
    /// The same the other way round: the one before it was wanted back.
    pub const TAKEN_BACK: &str = "taken_back";
}

/// By whom, as it is stored.
pub mod by {
    pub const PERSON: &str = "person";
    pub const PROGRAM: &str = "program";
}

/// The name that bytes have in the storage while a thing in the recycle bin has them. Another one than their own SHA-1, by which every version knows a
/// thing: an older one that forgets, undoes or adds a ghost can then not mean the one in the bin.
pub fn bin_name(file: &str) -> String {
    let text = format!("tmds-toolkit bin {file}");
    sha1_smol::Sha1::from(text).digest().to_string()
}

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
    /// The same about a block: a drive finds the one that it was made on by this.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "super::block_facts::if_known"
    )]
    pub block: Option<BlockFacts>,
    /// The same about a pack, for its row.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "super::block_facts::if_known"
    )]
    pub pack: Option<PackFacts>,
    /// The race a ghost is on, by its name in the files (`sta/easy/0`), if that is known. It only decides between races that fit
    /// ([`super::ghost::Races::places`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on: Option<String>,
    /// How a ghost looks on its track, if somebody has chosen anything (`docs/studio/ghost-list.md` 5). The session checks what is in it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub look: Option<Value>,
    /// Where a ghost is from: [`DRIVE`], [`FILE`] or [`PROGRAM`]. Without it nobody knows, as with all that were kept before there was this.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
    /// It was stored by itself after its finish, and nobody has done anything with it since: only such drives go when somebody makes room
    /// (`docs/studio/hunting.md` 7). Whatever a person does with it takes the mark away for good.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub by_itself: bool,
    /// Only in the recycle bin: when it got there (`since`), [`how`], by whom ([`by`]), and what its file was called (`was`). An older version of a save
    /// has the id of that save, too (`of`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    bin: Option<Value>,
    /// When somebody has put it back out of the bin. Whatever tidies up by itself one day leaves it alone then.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub put_back: Option<u64>,
    /// What a newer version has written there.
    #[serde(flatten)]
    more: Map<String, Value>,
}

/// A thing by its id and its file: [`Edit`].
pub type Meant = (String, String);

impl Item {
    pub fn meant(&self) -> Meant {
        (self.id.clone(), self.file.clone())
    }

    pub fn is_in_bin(&self) -> bool {
        self.kind.starts_with(DELETED)
    }

    /// What it is, in the bin or not.
    pub fn own_kind(&self) -> &str {
        self.kind.strip_prefix(DELETED).unwrap_or(&self.kind)
    }

    fn in_bin(&self, what: &str) -> Option<&Value> {
        self.bin.as_ref()?.get(what)
    }

    /// The SHA-1 of its bytes, in the bin or not.
    pub fn own_file(&self) -> &str {
        let was = self.in_bin("was").and_then(Value::as_str);
        was.filter(|_| self.is_in_bin()).unwrap_or(&self.file)
    }

    /// The same, if it is right: it becomes the name of a file again.
    fn was(&self) -> Option<&str> {
        let was = self.own_file();
        (is_hash(was) && bin_name(was) == self.file).then_some(was)
    }

    /// Whether it is known what its file was called.
    pub fn can_come_back(&self) -> bool {
        self.was().is_some()
    }

    /// Since when it is in the bin, in seconds since 1970.
    pub fn binned_at(&self) -> u64 {
        self.in_bin("since").and_then(Value::as_u64).unwrap_or(0)
    }

    /// See [`how`]. A newer version may have others.
    pub fn how(&self) -> &str {
        self.in_bin("how").and_then(Value::as_str).unwrap_or("")
    }

    pub fn is_by_program(&self) -> bool {
        self.in_bin("by").is_some_and(|by| by == by::PROGRAM)
    }

    /// For tests: without the mark of having been put back, which is all that is new then.
    #[cfg(test)]
    pub fn unmarked(&self) -> Self {
        Self {
            put_back: None,
            ..self.clone()
        }
    }

    /// Of which save it is another version, by its id.
    pub fn version_of(&self) -> Option<&str> {
        self.in_bin("of")?.as_str()
    }

    fn is_version_of(&self, id: &str) -> bool {
        self.version_of() == Some(id)
    }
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
    /// As [`Item::block`].
    pub block: Option<BlockFacts>,
    /// As [`Item::pack`].
    pub pack: Option<PackFacts>,
    /// As [`Item::on`].
    pub on: Option<String>,
    /// As [`Item::look`].
    pub look: Option<Value>,
    /// As [`Item::from`].
    pub from: Option<&'static str>,
    /// As [`Item::by_itself`].
    pub by_itself: bool,
}

/// One change to the library. Things that are there are meant by their id **and** their bytes, so that a window that has not noticed
/// a change never changes something else.
#[derive(Clone)]
pub enum Edit {
    Keep(NewItem),
    /// Newer bytes. It stays the same thing, with its id, its name and its date. What it was goes into the recycle bin as a thing of its own; see [`how`].
    /// If the new bytes are there as a version of the same save, they come out of it.
    Replace {
        id: String,
        file: String,
        new: NewItem,
        how: &'static str,
    },
    /// Newer bytes of a track, which changes all the time. What it was goes at once: its file has the states that somebody can go back to.
    /// The same of a block, but only if no drive on the list can need what it was. Else it is an [`Edit::Replace`] ([`Index::as_made`]).
    Rewrite {
        id: String,
        file: String,
        new: NewItem,
    },
    Rename {
        id: String,
        file: String,
        name: String,
    },
    /// A thing of the kind [`OTHER`] is a block: an older version has made the list anew, and did not know what that is. Its name counts only if nobody has given it another one.
    /// Of a block that is known as one, what the list says of it.
    Recognise {
        id: String,
        file: String,
        kind: &'static str,
        name: String,
        block: BlockFacts,
    },
    /// The same for a thing of the kind [`OTHER`] that is a pack.
    RecognisePack {
        id: String,
        file: String,
        name: String,
        pack: PackFacts,
        on: Option<String>,
    },
    /// A ghost belongs on this race: somebody has said so.
    Place {
        id: String,
        file: String,
        on: String,
    },
    /// Off the list at once, and its bytes with it: the game, and what has only just been added.
    Forget {
        id: String,
        file: String,
    },
    /// Into the recycle bin. If one of them is not as it was meant, none goes. A damaged one stays: nobody could put it back. See [`how`] and [`by`].
    Move {
        items: Vec<Meant>,
        how: &'static str,
        by: &'static str,
    },
    /// Out of the bin again, just as they were, as many as there is room for. One whose bytes are in the library already stays in the bin, and so does a
    /// damaged one. Of several at once also those that are another version of a save that is there: whoever wants one of these takes it by itself.
    PutBack(Vec<Meant>),
    /// For good, out of the bin or out of the library. Whatever is not as it was meant stays.
    Delete(Vec<Meant>),
    /// Where these ghosts are from ([`Item::from`]). What is not there any more is left out.
    From {
        items: Vec<Meant>,
        /// `None`: nobody has said anything.
        from: Option<&'static str>,
    },
    /// Somebody cares for these: they were not only stored by themselves.
    Touch(Vec<Meant>),
    /// How ghosts look now, by the hash of their files. What is not there any more is left out.
    Look(Vec<(String, Option<Value>)>),
    /// What is in the files with these hashes and not on the list: an older version has written it anew.
    Know(Vec<(String, Learnt)>),
    /// So many more tries on these tracks, by their names in the files: [`Index::tries`].
    Tries(Vec<(String, u32)>),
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
            Self::Keep(new) | Self::Replace { new, .. } | Self::Rewrite { new, .. } => Some(new),
            Self::Rename { .. }
            | Self::Recognise { .. }
            | Self::RecognisePack { .. }
            | Self::Place { .. }
            | Self::Forget { .. }
            | Self::Move { .. }
            | Self::PutBack(_)
            | Self::Delete(_)
            | Self::From { .. }
            | Self::Touch(_)
            | Self::Look(_)
            | Self::Know(_)
            | Self::Tries(_) => None,
        }
    }

    /// The things whose bytes get another name.
    fn moves(&self) -> &[Meant] {
        match self {
            Self::Move { items, .. } | Self::PutBack(items) => items,
            _ => &[],
        }
    }

    /// The same for those of them that are not damaged. `None`: there are none left.
    fn without(&self, damaged: &[String]) -> Option<Self> {
        let whole = self.moves().iter().filter(|m| !damaged.contains(&m.1));
        let items: Vec<Meant> = whole.cloned().collect();
        match self {
            Self::Move { .. } | Self::PutBack(_) if items.is_empty() => None,
            Self::Move { how, by, .. } => Some(Self::Move { items, how, by }),
            Self::PutBack(_) => Some(Self::PutBack(items)),
            other => Some(other.clone()),
        }
    }

    /// Whether it takes things off the list for good. Then that has to be true.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn deletes(&self) -> bool {
        matches!(self, Self::Forget { .. } | Self::Delete(_))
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
    /// The id of what the last change has added as something new, for whoever has asked for it. Not stored.
    #[serde(skip)]
    pub made: Option<String>,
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
            made: None,
            more: Map::new(),
        }
    }
}

#[cfg(test)]
thread_local! {
    /// How often somebody has gone through the whole list to find something.
    pub static LOOKED_THROUGH: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

fn looks_through() {
    #[cfg(test)]
    LOOKED_THROUGH.with(|n| n.set(n.get() + 1));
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

    /// What is kept under this id. Not in the recycle bin: whoever means that says so ([`Index::entry`]).
    pub fn item(&self, id: &str) -> Option<&Item> {
        self.kept().find(|i| i.id == id)
    }

    /// The same, wherever it is.
    pub fn entry(&self, id: &str) -> Option<&Item> {
        self.items.iter().find(|i| i.id == id)
    }

    /// The item with these bytes. There is one at most, and it is not in the recycle bin: what is there has another name. **Not for every frame:** that is
    /// what [`super::Library::with_file`] is for.
    pub fn with_file(&self, file: &str) -> Option<&Item> {
        looks_through();
        self.items.iter().find(|i| i.file == file)
    }

    /// What is kept, without the recycle bin.
    pub fn kept(&self) -> impl Iterator<Item = &Item> {
        looks_through();
        self.items.iter().filter(|i| !i.is_in_bin())
    }

    pub fn binned(&self) -> impl Iterator<Item = &Item> {
        looks_through();
        self.items.iter().filter(|i| i.is_in_bin())
    }

    /// The thing in the bin that has these bytes, by their own SHA-1. Of several, the one that was moved there last.
    pub fn binned_with(&self, own_file: &str) -> Option<&Item> {
        let its = self.binned().filter(|i| i.own_file() == own_file);
        its.filter(|i| i.was().is_some())
            .max_by_key(|i| i.binned_at())
    }

    /// How often the person has begun on this track, by its name in the files, as far as that was written.
    pub fn tries(&self, track: &str) -> u64 {
        let there = self.more.get(TRIES).and_then(|t| t.get(track));
        there.and_then(Value::as_u64).unwrap_or(0)
    }

    /// How large one of this kind can be, how large all together, and what it is called if that is too much.
    fn room_of(kind: &str) -> Option<(u64, u64, Trouble)> {
        match kind {
            BLOCK => Some((MAX_BLOCK, MAX_BLOCKS, Trouble::NoRoomForBlocks)),
            PACK => Some((MAX_PACK, MAX_PACKS, Trouble::NoRoomForPacks)),
            _ => None,
        }
    }

    /// Whether this block or pack may be stored: it is not too large, and neither are all together then. What is there already needs no room.
    pub fn has_room_for(&self, new: &NewItem) -> bool {
        let is_there = self.with_file(&new.file).is_some() || self.binned_with(&new.file).is_some();
        let Some((one, all, _)) = Self::room_of(new.kind) else {
            return true;
        };
        is_there || new.len <= one && self.len_of_kind(new.kind) + new.len <= all
    }

    /// How many bytes all blocks have, wherever they are.
    pub fn blocks_len(&self) -> u64 {
        self.len_of_kind(BLOCK)
    }

    fn len_of_kind(&self, kind: &str) -> u64 {
        Self::len_of(self.items.iter().filter(|i| i.own_kind() == kind))
    }

    /// Whether nothing more can be kept, as far as the number tells.
    pub fn is_full(&self) -> bool {
        self.kept().count() >= MAX_KEPT || self.items.len() >= MAX_ITEMS
    }

    /// The same for a drive that is to be stored by itself: see [`FOR_TRACKS`].
    pub fn is_full_for_drives(&self) -> bool {
        self.is_full() || self.has_all_drives()
    }

    /// Whether that is so because of what is kept, and not of what is in the bin.
    pub fn has_all_drives(&self) -> bool {
        let others = self.kept().filter(|i| i.kind != TRACK).count();
        others >= MAX_KEPT - FOR_TRACKS || self.kept().count() >= MAX_KEPT
    }

    /// How many bytes these have together. Several things in the bin can have the same.
    pub fn len_of<'a>(items: impl Iterator<Item = &'a Item>) -> u64 {
        let mut seen = std::collections::HashSet::new();
        let one = items.filter(|i| seen.insert(i.file.as_str()));
        one.fold(0, |sum, i| sum.saturating_add(i.len))
    }

    /// Whether the last change was the first that there ever was to this list: it has had no number before.
    pub fn was_new(&self) -> bool {
        self.next == 1 + u64::from(self.made.is_some())
    }

    fn changed(&mut self, now: u64) {
        // By the clock, so that a list made anew after "Forget everything" is not taken for an older one.
        self.generation = (self.generation + 1).max(now.saturating_mul(1000));
    }

    /// Whether a drive on the list, in the recycle bin or not, can need this version of a block once there is only the new one. In doubt it does.
    fn is_needed(&self, old: &Item, new: &NewItem) -> bool {
        let Some(block) = &old.block else { return true };
        let is_same = |new: &BlockFacts| new.has_same_shapes(block);
        if !block.has_shape() || new.block.as_ref().is_some_and(is_same) {
            return false;
        }
        let mut drives = self.items.iter().filter(|i| i.own_kind() == GHOST);
        drives.any(|i| i.ghost.as_ref().is_none_or(|g| g.may_need(block)))
    }

    /// What a block is called when its next version is stored. **Its name in the library stays,** as somebody may have given it that there, unless the block itself has got another one since.
    fn next_name(old: &Item, new: &NewItem) -> String {
        let name = |b: &Option<BlockFacts>| b.as_ref().and_then(|b| b.name.clone());
        match (name(&old.block), name(&new.block)) {
            (Some(was), Some(is)) if was != is => new.name.clone(),
            _ => old.name.clone(),
        }
    }

    /// What this change calls the thing that it stores, as far as this list knows.
    pub fn name_after(&self, edit: &Edit) -> Option<String> {
        let new = edit.new_item()?;
        let old = match edit {
            Edit::Rewrite { id, .. } | Edit::Replace { id, .. } if new.kind == BLOCK => {
                return self.item(id).map(|old| Self::next_name(old, new));
            }
            Edit::Keep(_) => self.with_file(&new.file).or(self.binned_with(&new.file)),
            _ => None,
        };
        Some(old.map_or(&new.name, |i| &i.name).clone())
    }

    /// The next version of a block takes the place of the last one only where no drive needs that. **This list knows it, and not the one of a window,** which may not have seen yet what
    /// another one has stored.
    fn as_made<'e>(&self, edit: &'e Edit) -> Cow<'e, Edit> {
        if let Edit::Rewrite { id, file, new } = edit
            && new.kind == BLOCK
            && new.file != *file
            && let Some(old) = self.item(id).filter(|i| i.file == *file)
            && self.is_needed(old, new)
        {
            return Cow::Owned(Edit::Replace {
                id: id.clone(),
                file: file.clone(),
                new: new.clone(),
                how: how::UPDATED,
            });
        }
        Cow::Borrowed(edit)
    }

    /// The files on this list that would get another name by a change. Whoever makes it looks first whether they are whole.
    pub fn renamed_by(&self, edit: &Edit) -> Vec<String> {
        let edit = &*self.as_made(edit);
        let files: HashMap<&str, &str> = self.files_by_id();
        let is_there = |id: &str, file: &str| files.get(id) == Some(&file);
        let mut all: Vec<String> = match edit {
            Edit::Replace { id, file, .. } if is_there(id, file) => vec![file.clone()],
            _ => {
                let there = edit.moves().iter().filter(|(id, file)| is_there(id, file));
                there.map(|m| m.1.clone()).collect()
            }
        };
        all.sort();
        all.dedup();
        all
    }

    fn files_by_id(&self) -> HashMap<&str, &str> {
        let all = self.items.iter();
        all.map(|i| (i.id.as_str(), i.file.as_str())).collect()
    }

    /// [`Index::make_with`] where nothing is damaged.
    #[cfg(test)]
    pub fn make(&mut self, edit: &Edit, now: u64) -> Result<Vec<(String, String)>, Trouble> {
        self.make_with(edit, now, &[])
    }

    /// Makes a change, if there is room for it in the list. `damaged`: those of [`Index::renamed_by`] that are. The second names that bytes need for it, each
    /// beside the one they have: **they have to have both before this list is stored.** Of what is in [`Index::gone`] nothing goes before that either.
    ///
    /// # Errors
    /// As [`Index::apply`], and [`Trouble::TooMany`]; [`Trouble::NoRoomForBlocks`]; [`Trouble::NoRoomForPacks`]; [`Trouble::Damaged`] if nothing is left of the change. This list is of no use then.
    pub fn make_with(
        &mut self,
        edit: &Edit,
        now: u64,
        damaged: &[String],
    ) -> Result<Vec<(String, String)>, Trouble> {
        let edit = &edit.without(damaged).ok_or(Trouble::Damaged)?;
        let edit = &*self.as_made(edit);
        let room = edit.new_item().and_then(|n| {
            let (one, all, why) = Self::room_of(n.kind)?;
            Some((n.len > one, all, why, n.kind, self.len_of_kind(n.kind)))
        });
        let had: HashMap<String, String> = {
            let all = self.files_by_id().into_iter();
            all.map(|(id, file)| (id.to_owned(), file.to_owned()))
                .collect()
        };
        let kept = self.kept().count();
        self.apply(edit, now)?;
        let mut names = Vec::new();
        match edit {
            Edit::Move { .. } | Edit::PutBack(_) => {
                for i in &self.items {
                    if let Some(from) = had.get(&i.id).filter(|f| **f != i.file) {
                        names.push((from.clone(), i.file.clone()));
                    }
                }
                names.sort();
                names.dedup();
            }
            // Nobody could ever read what it was before.
            Edit::Replace { id, file, .. } if damaged.contains(file) => {
                let name = bin_name(file);
                self.items
                    .retain(|i| !(i.is_version_of(id) && i.file == name));
            }
            Edit::Replace { file, .. } => names.push((file.clone(), bin_name(file))),
            _ => {}
        }
        if let Some((is_large, all, why, kind, before)) = room {
            let now = self.len_of_kind(kind);
            if now > before && (is_large || now > all) {
                return Err(why);
            }
        }
        let now_kept = self.kept().count();
        let is_one_more = matches!(edit, Edit::Keep(_)) && now_kept > kept;
        let is_longer = self.items.len() > had.len();
        if is_longer && self.items.len() > MAX_ITEMS || is_one_more && now_kept > MAX_KEPT {
            return Err(Trouble::TooMany);
        }
        let most = match edit {
            Edit::Keep(_) if is_longer => MAX_TO_ADD,
            // They make room, or need none.
            Edit::PutBack(_) | Edit::Delete(_) | Edit::Forget { .. } => return Ok(names),
            _ => MAX_TO_CHANGE,
        };
        if self.to_json().len() > most {
            return Err(Trouble::TooMany);
        }
        Ok(names)
    }

    /// Bytes under this name are wanted, whatever was to happen with them.
    fn wants(&mut self, file: &str) {
        self.gone.retain(|g| g != file);
    }

    /// A thing does not have this file any more. **The one place where bytes are given up:** only when nothing on the list has them, neither in the
    /// library nor in the recycle bin.
    fn lets_go(&mut self, file: &str) {
        if self.with_file(file).is_none() && !self.gone.iter().any(|g| g == file) {
            self.gone.push(file.to_owned());
        }
    }

    /// A thing with these bytes is gone for good. Its bytes go under their other name, too, if nothing has that: a window that was closed in the middle of
    /// moving it can have left them there, and whoever finds them would take them for something that was lost.
    fn is_deleted(&mut self, file: &str, own: Option<&str>) {
        self.lets_go(file);
        if let Some(own) = own {
            self.lets_go(own);
            self.lets_go(&bin_name(own));
        }
    }

    /// Puts a thing into the recycle bin, where it is on the list.
    fn put_into_bin(&mut self, at: usize, how: &str, by: &str, now: u64) {
        let i = &mut self.items[at];
        let was = std::mem::take(&mut i.file);
        i.file = bin_name(&was);
        i.kind = format!("{DELETED}{}", i.kind);
        i.bin =
            Some(serde_json::json!({ "since": now, "how": how, "by": by, "was": was.as_str() }));
        let file = i.file.clone();
        self.wants(&file);
        self.lets_go(&was);
    }

    /// What it is called then. An older version of a block comes back beside the one that has its name: nobody could tell the two apart.
    fn name_out_of_bin(&self, at: usize) -> String {
        const OLDER: &str = " (older)";
        let i = &self.items[at];
        let taken: Vec<&str> = self.kept().map(|i| i.name.as_str()).collect();
        let accepted = |name: &str| super::rules::accepted(name, &taken);
        if i.own_kind() != BLOCK || accepted(&i.name).as_deref() == Some(i.name.as_str()) {
            return i.name.clone();
        }
        let name = match i.version_of() {
            Some(_) if !i.name.ends_with(OLDER) => {
                let room = super::rules::MAX_NAME - OLDER.len();
                let start: String = i.name.chars().take(room).collect();
                format!("{}{OLDER}", start.trim_end())
            }
            _ => i.name.clone(),
        };
        accepted(&name).unwrap_or(name)
    }

    /// Takes it out again. It has everything that it had, and its place on the list.
    fn out_of_bin(&mut self, at: usize, now: u64) {
        let name = self.name_out_of_bin(at);
        let i = &mut self.items[at];
        let Some(was) = i.was().map(str::to_owned) else {
            return;
        };
        i.name = name;
        i.kind = i.own_kind().to_owned();
        i.bin = None;
        i.put_back = Some(now);
        i.by_itself = false;
        let file = std::mem::replace(&mut i.file, was.clone());
        self.wants(&was);
        self.lets_go(&file);
    }

    /// Bytes that are stored as those of things in the bin, which no list knows: an older version has made a list anew, and could not know them.
    /// Whether there is room for them.
    pub fn found(&mut self, things: &[NewItem], now: u64) -> bool {
        let mut more = self.clone();
        for new in things {
            let is_known = more.with_file(&new.file).is_some()
                || more.with_file(&bin_name(&new.file)).is_some();
            if new.kind == GAME || is_known {
                continue;
            }
            more.add(new, now);
            let last = more.items.len() - 1;
            more.put_into_bin(last, how::FOUND, by::PERSON, now);
            // They were never there under this name.
            more.wants(&new.file);
            more.changed(now);
        }
        more.made = None;
        let fits = more.to_json().len() <= MAX_TO_CHANGE;
        if fits {
            *self = more;
        }
        fits
    }

    /// Makes a change. `now`: in seconds since 1970.
    ///
    /// # Errors
    /// [`Trouble::Changed`]: the thing that was meant is not as it was; [`Trouble::Damaged`]: nobody can say what its file was called. Nothing is to be
    /// stored then.
    pub fn apply(&mut self, edit: &Edit, now: u64) -> Result<(), Trouble> {
        self.made = None;
        match edit {
            Edit::Keep(new) => self.keep(new, now),
            Edit::Replace { id, file, new, how } => {
                // Two things never have the same bytes.
                if self.with_file(&new.file).is_some() {
                    return Err(Trouble::Changed);
                }
                let number = self.next;
                let item = self.meant(id, file)?;
                let mut old = item.clone();
                if new.kind == BLOCK {
                    item.name = Self::next_name(&old, new);
                }
                item.file.clone_from(&new.file);
                item.len = new.len;
                item.source.clone_from(&new.source);
                item.block.clone_from(&new.block);
                item.updated = Some(now);
                // As in `add`.
                old.id = format!("s{number}");
                self.next += 1;
                // The version that is wanted again does not stay in the bin as well.
                let name = bin_name(&new.file);
                let is_it = |i: &Item| i.file == name && i.is_version_of(id);
                self.items.retain(|i| !is_it(i));
                let at = self.items.iter().position(|i| i.id == *id);
                let at = at.map_or(self.items.len(), |at| at + 1);
                self.items.insert(at, old);
                self.put_into_bin(at, how, by::PERSON, now);
                if let Some(bin) = self.items[at].bin.as_mut().and_then(Value::as_object_mut) {
                    bin.insert("of".into(), id.as_str().into());
                }
                self.wants(&new.file);
                self.lets_go(&name);
                self.changed(now);
            }
            Edit::Rewrite { id, file, new } => {
                if self.item(id).is_some_and(|i| i.file == new.file) {
                    // Another window has stored exactly this.
                    return Ok(());
                }
                if self.with_file(&new.file).is_some() {
                    return Err(Trouble::Changed);
                }
                let item = self.meant(id, file)?;
                item.name = match new.kind {
                    BLOCK => Self::next_name(item, new),
                    _ => new.name.clone(),
                };
                item.kind = new.kind.into();
                item.file.clone_from(&new.file);
                item.len = new.len;
                item.block.clone_from(&new.block);
                item.updated = Some(now);
                self.wants(&new.file);
                self.lets_go(file);
                self.changed(now);
            }
            Edit::Rename { id, file, name } => {
                let i = self.meant(id, file)?;
                i.name.clone_from(name);
                i.by_itself = false;
                self.changed(now);
            }
            Edit::Recognise {
                id,
                file,
                kind,
                name,
                block,
            } => {
                let i = self.meant(id, file)?;
                let is_other = i.kind == OTHER;
                if is_other {
                    i.kind = (*kind).into();
                    if super::rules::is_nobodys_name(&i.name) {
                        i.name.clone_from(name);
                    }
                }
                if i.kind == *kind {
                    let more = i.block.take().map(|b| b.more).unwrap_or_default();
                    i.block = Some(BlockFacts {
                        more,
                        ..block.clone()
                    });
                    self.changed(now);
                }
            }
            Edit::RecognisePack {
                id,
                file,
                name,
                pack,
                on,
            } => {
                let i = self.meant(id, file)?;
                if i.kind == OTHER {
                    i.kind = PACK.into();
                    if super::rules::is_nobodys_name(&i.name) {
                        i.name.clone_from(name);
                    }
                    (i.pack, i.on) = (Some(pack.clone()), on.clone());
                    self.changed(now);
                }
            }
            Edit::Place { id, file, on } => {
                self.meant(id, file)?.on = Some(on.clone());
                self.changed(now);
            }
            Edit::From { items, from } => {
                for (id, file) in items {
                    if let Ok(i) = self.meant(id, file) {
                        i.from = from.map(str::to_owned);
                        i.by_itself = false;
                    }
                }
                self.changed(now);
            }
            Edit::Touch(items) => {
                for (id, file) in items {
                    if let Ok(i) = self.meant(id, file) {
                        i.by_itself = false;
                    }
                }
                self.changed(now);
            }
            Edit::Look(looks) => {
                for (file, look) in looks {
                    // One that has gone into the recycle bin before they could be stored comes back with them.
                    let id = self.with_file(file).or(self.binned_with(file));
                    let id = id.map(|i| i.id.clone());
                    if let Some(i) = self.items.iter_mut().find(|i| Some(&i.id) == id.as_ref()) {
                        i.look.clone_from(look);
                        i.by_itself = false;
                    }
                }
                self.changed(now);
            }
            Edit::Know(all) => {
                for i in &mut self.items {
                    let known = all.iter().find(|(file, _)| file == i.own_file());
                    if let (Some((_, known)), Some(facts)) = (known, i.ghost.as_mut()) {
                        facts.retries = facts.retries.or(known.retries);
                        facts.going = facts.going.or(known.going);
                        facts.kind = facts.kind.or(known.kind);
                        facts.own = facts.own.take().or_else(|| known.own.clone());
                        if let Some(hash) = &known.given_away
                            && super::laid_out::given_away(facts).is_none()
                        {
                            super::laid_out::know(facts, hash);
                        }
                    }
                }
                self.changed(now);
            }
            Edit::Tries(all) => {
                let there = self.more.entry(TRIES).or_insert_with(|| Map::new().into());
                // Whatever else a newer version has there is not ours to change.
                if let Some(there) = there.as_object_mut() {
                    for (track, n) in all {
                        let before = there.get(track).map_or(Some(0), Value::as_u64);
                        if let Some(before) = before {
                            let now = before.saturating_add((*n).into());
                            there.insert(track.clone(), now.into());
                        }
                    }
                }
                self.changed(now);
            }
            Edit::Forget { id, file } => {
                let before = self.items.len();
                self.items.retain(|i| !(i.id == *id && i.file == *file));
                if self.items.len() < before {
                    self.is_deleted(file, Some(file));
                    self.changed(now);
                } else if self.entry(id).is_some() || self.with_file(file).is_some() {
                    // It has newer bytes, or another window has added the same ones again: they are not forgotten.
                    return Err(Trouble::Changed);
                }
            }
            Edit::Move { items, how, by } => {
                for (id, file) in items {
                    let is_it = |i: &Item| i.id == *id && i.file == *file;
                    if let Some(at) = self.items.iter().position(is_it) {
                        if self.items[at].is_in_bin() || self.items[at].kind == GAME {
                            return Err(Trouble::Changed);
                        }
                        self.put_into_bin(at, how, by, now);
                    } else if self
                        .entry(id)
                        .is_some_and(|i| i.is_in_bin() && i.own_file() == file)
                    {
                        // Another window has been faster.
                    } else {
                        return Err(Trouble::Changed);
                    }
                }
                self.changed(now);
            }
            Edit::PutBack(items) => {
                let (mut any, mut moved, mut is_forged) = (false, false, false);
                let mut kept = self.kept().count();
                let mut saves = self.kept().filter(|i| i.kind == SAVE).count();
                // The versions behind the saves: one of those may be about to come back.
                let is_version = |(id, _): &&Meant| {
                    let i = self.entry(id);
                    i.is_some_and(|i| i.version_of().is_some())
                };
                let (versions, rest): (Vec<&Meant>, Vec<&Meant>) =
                    items.iter().partition(is_version);
                let is_alone = items.len() == 1;
                for (id, file) in rest.into_iter().chain(versions) {
                    let is_it = |i: &Item| i.id == *id && i.file == *file && i.is_in_bin();
                    let Some(at) = self.items.iter().position(is_it) else {
                        // It is back already, by another window.
                        any |= self.item(id).is_some();
                        continue;
                    };
                    any = true;
                    let is_save = self.items[at].own_kind() == SAVE;
                    let Some(was) = self.items[at].was() else {
                        is_forged = true;
                        continue;
                    };
                    let has_room = kept < MAX_KEPT && !(is_save && saves >= MAX_SAVES);
                    let of = self.items[at].version_of();
                    let is_there = of.is_some_and(|of| self.item(of).is_some());
                    if has_room && (is_alone || !is_there) && self.with_file(was).is_none() {
                        self.out_of_bin(at, now);
                        moved = true;
                        kept += 1;
                        saves += usize::from(is_save);
                    }
                }
                if !any {
                    return Err(Trouble::Changed);
                }
                if is_forged && !moved {
                    return Err(Trouble::Damaged);
                }
                self.changed(now);
            }
            Edit::Delete(items) => {
                let meant: HashSet<&Meant> = items.iter().collect();
                let mut gone = Vec::new();
                self.items.retain(|i| {
                    let goes = meant.contains(&i.meant());
                    if goes {
                        let own = if i.is_in_bin() {
                            i.was()
                        } else {
                            Some(&*i.file)
                        };
                        gone.push((i.file.clone(), own.map(str::to_owned)));
                    }
                    !goes
                });
                for (file, own) in gone {
                    self.is_deleted(&file, own.as_deref());
                }
                self.changed(now);
            }
        }
        Ok(())
    }

    fn meant(&mut self, id: &str, file: &str) -> Result<&mut Item, Trouble> {
        let mut items = self.items.iter_mut();
        let item = items.find(|i| i.id == id && i.file == file);
        item.ok_or(Trouble::Changed)
    }

    /// What is there already, by its bytes, stays as it is. What is in the recycle bin comes back out of it: it is the same thing, with its name.
    fn keep(&mut self, new: &NewItem, now: u64) {
        self.changed(now);
        self.wants(&new.file);
        if self.with_file(&new.file).is_some() {
            return;
        }
        let id = self.binned_with(&new.file).map(|i| i.id.clone());
        match id.and_then(|id| self.items.iter().position(|i| i.id == id)) {
            Some(at) => self.out_of_bin(at, now),
            None => self.add(new, now),
        }
    }

    fn add(&mut self, new: &NewItem, now: u64) {
        let number = self.next;
        self.next += 1;
        // As in docs/studio/session.md 2. There is one game, and no letter for it.
        let id = match new.kind {
            GAME => format!("{GAME}{number}"),
            SAVE => format!("s{number}"),
            // A file, not a ghost of an open project: those are `g1`.
            GHOST => format!("gf{number}"),
            // The same for a track.
            TRACK => format!("tf{number}"),
            BLOCK => format!("bf{number}"),
            PACK => format!("pf{number}"),
            _ => format!("f{number}"),
        };
        self.made = Some(id.clone());
        self.items.push(Item {
            id,
            kind: new.kind.into(),
            name: new.name.clone(),
            file: new.file.clone(),
            len: new.len,
            added: now,
            updated: None,
            source: new.source.clone(),
            ghost: new.ghost.clone(),
            block: new.block.clone(),
            pack: new.pack.clone(),
            on: new.on.clone(),
            look: new.look.clone(),
            from: new.from.map(str::to_owned),
            by_itself: new.by_itself,
            bin: None,
            put_back: None,
            more: Map::new(),
        });
    }

    /// A list of these things, whose own is lost.
    pub fn of(things: impl IntoIterator<Item = NewItem>, now: u64) -> Self {
        let mut index = Self::default();
        for new in things {
            index.keep(&new, now);
        }
        index.made = None;
        index
    }

    /// A list of these things only, for a file that may be passed on: it does not say when anything was added or changed,
    /// nor what a newer version has written there, whatever that is. What there is to say of a block or a pack is in its file, and is read from there again.
    pub fn only(&self, wanted: impl Fn(&Item) -> bool) -> Self {
        let items = self.items.iter().filter(|i| wanted(i));
        let items = items.map(|i| Item {
            added: 0,
            updated: None,
            look: None,
            block: None,
            pack: None,
            by_itself: false,
            bin: None,
            put_back: None,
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
        for i in std::mem::take(&mut self.items) {
            let own = if i.is_in_bin() {
                i.was()
            } else {
                Some(&*i.file)
            };
            self.is_deleted(&i.file, own);
        }
        self.more.remove(TRIES);
        self.changed(now);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn new(kind: &'static str, digit: char) -> NewItem {
        NewItem {
            kind,
            name: format!("a {kind}"),
            file: digit.to_string().repeat(40),
            len: 5,
            source: None,
            ghost: None,
            block: None,
            pack: None,
            on: None,
            look: None,
            from: None,
            by_itself: false,
        }
    }

    fn forget(i: &mut Index, id: &str, file: &str) -> Result<(), Trouble> {
        let (id, file) = (id.into(), file.into());
        i.apply(&Edit::Forget { id, file }, 3)
    }

    fn unusable(json: &str) -> Unusable {
        match Index::parse(json.as_bytes()) {
            Err(e) => e,
            Ok(_) => panic!("it is used"),
        }
    }

    /// They are added, an older version keeps them, nobody gets them with a file, and they go with everything else.
    #[test]
    fn tries_are_added() {
        let of = |i: &Index| (i.tries("sta/practice/0"), i.tries("sta/easy/0"));
        let more = |a, b| {
            let all = [("sta/practice/0", a), ("sta/easy/0", b)];
            Edit::Tries(all.map(|(t, n)| (t.to_owned(), n)).to_vec())
        };
        let mut i = Index::default();
        i.keep(&new(GHOST, 'a'), 1);
        assert_eq!(of(&i), (0, 0));
        assert!(!String::from_utf8_lossy(&i.to_json()).contains(TRIES));
        i.make(&more(136, 0), 2).unwrap_or_else(|e| panic!("{e:?}"));
        let before = i.generation;
        i.make(&more(1, 5), 2).unwrap_or_else(|e| panic!("{e:?}"));
        assert_eq!((of(&i), i.items.len()), ((137, 5), 1));
        assert!(i.generation > before, "another window notices");
        let back = Index::parse(&i.to_json()).unwrap_or_else(|e| panic!("{e:?}"));
        assert_eq!(of(&back), (137, 5));
        // The version that is live.
        use super::super::live;
        let old = live::index::Index::parse(&i.to_json());
        let mut old = old.unwrap_or_else(|e| panic!("{e:?}"));
        let id = old.items[0].id.clone();
        let edit = live::index::Edit::Rename {
            id,
            file: "a".repeat(40),
            name: "another".into(),
        };
        old.apply(&edit, 3).unwrap_or_else(|e| panic!("{e:?}"));
        let back = Index::parse(&old.to_json()).unwrap_or_else(|e| panic!("{e:?}"));
        assert_eq!(
            (of(&back), back.items[0].name.as_str()),
            ((137, 5), "another")
        );
        assert_eq!(of(&i.only(|_| true)), (0, 0));
        i.forget_all(4);
        assert_eq!(of(&i), (0, 0));
    }

    fn block(digit: char, shape: &str) -> NewItem {
        let facts = serde_json::json!({ "id": "1", "revision": 1, "stands_for": "sta/0x02", "ground": shape, "of_the_game": "yes" });
        NewItem {
            block: serde_json::from_value(facts).ok(),
            ..new(BLOCK, digit)
        }
    }

    /// A drive in the toolkit. `on`: the shape of the block it was made on, if the list says it; `kind`: by which rules.
    fn drive(digit: char, on: Option<&str>, kind: Option<&str>) -> NewItem {
        let own = on.map(|s| {
            serde_json::json!({ "plain": "ab".repeat(20), "blocks": [{ "stands_for": "sta/0x02", "ground": s }] })
        });
        let facts = serde_json::json!({ "time": 9, "laps": 1, "checkpoints": 1, "start": [0, 0, 0], "track": "cd".repeat(20), "kind": kind, "own": own });
        NewItem {
            ghost: Some(serde_json::from_value(facts).expect("facts")),
            ..new(GHOST, digit)
        }
    }

    /// The next version of a block destroys the last one only if no drive can need that: not one in the bin either, nor one of which an older version has dropped what it was made on.
    #[test]
    fn the_next_version_of_a_block_destroys_nothing_that_is_needed() {
        let next = |old: &NewItem, new: NewItem, drive: Option<NewItem>, is_binned: bool| {
            let mut i = Index::default();
            i.make(&Edit::Keep(old.clone()), 1).expect("kept");
            if let Some(d) = drive {
                i.make(&Edit::Keep(d), 1).expect("kept");
                if is_binned {
                    let items = vec![i.items[1].meant()];
                    let (how, by) = (how::MOVED, by::PERSON);
                    i.make(&Edit::Move { items, how, by }, 2).expect("moved");
                }
            }
            let (id, file) = i.items[0].meant();
            let edit = Edit::Rewrite { id, file, new };
            let renamed = i.renamed_by(&edit);
            let names = i.make(&edit, 3).unwrap_or_else(|e| panic!("{e:?}"));
            assert_eq!(
                renamed.len(),
                names.len(),
                "whoever stores it knows it before"
            );
            let blocks: Vec<bool> = i
                .items
                .iter()
                .filter(|i| i.own_kind() == BLOCK)
                .map(Item::is_in_bin)
                .collect();
            assert!(!blocks[0], "the new one is there");
            // Its bytes go exactly when it is not in the bin.
            assert_eq!(
                i.gone.contains(&old.file) && names.is_empty(),
                blocks.len() == 1
            );
            blocks.len() == 2
        };
        let old = block('a', "11");
        let race = Some("race");
        for (what, new, drive, is_kept) in [
            ("nobody drove on it", block('b', "22"), None, false),
            (
                "another block",
                block('b', "22"),
                Some(drive('d', Some("33"), race)),
                false,
            ),
            (
                "the game's own",
                block('b', "22"),
                Some(drive('d', None, race)),
                false,
            ),
            (
                "driven on",
                block('b', "22"),
                Some(drive('d', Some("11"), race)),
                true,
            ),
            (
                "the same shapes",
                block('b', "11"),
                Some(drive('d', Some("11"), race)),
                false,
            ),
            (
                "nobody can say",
                block('b', "22"),
                Some(drive('d', None, None)),
                true,
            ),
        ] {
            for is_binned in [false, true] {
                assert_eq!(
                    next(&old, new.clone(), drive.clone(), is_binned),
                    is_kept,
                    "{what} {is_binned}"
                );
            }
        }
        // The list has lost what the block is.
        let bare = new(BLOCK, 'a');
        assert!(next(&bare, block('b', "22"), None, false));
    }

    /// A name that somebody has given in the library stays when the next version comes, however that is stored. If the block itself is called otherwise since, that counts.
    #[test]
    fn a_blocks_name_in_the_library_stays() {
        let called = |digit, own: Option<&str>, name: &str| {
            let mut new = block(digit, "11");
            new.name = name.into();
            new.block.as_mut().expect("facts").name = own.map(str::to_owned);
            new
        };
        for (was, renamed, is, then) in [
            (Some("Hill"), Some("My ramp"), "Hill", "My ramp"),
            (Some("Hill"), Some("My ramp"), "Dune", "Dune"),
            (Some("Hill"), None, "Dune", "Dune"),
            // It was the second of that name.
            (Some("Hill"), Some("Hill 2"), "Hill", "Hill 2"),
            // The editor calls it now what the library does.
            (Some("Hill"), Some("My ramp"), "My ramp", "My ramp"),
            // Nobody knows what it was called in its file.
            (None, Some("My ramp"), "Hill", "My ramp"),
        ] {
            for is_replaced in [false, true] {
                let mut i = Index::default();
                i.make(&Edit::Keep(called('a', was, "Hill")), 1)
                    .expect("kept");
                let (id, file) = i.items[0].meant();
                if let Some(name) = renamed {
                    let (id, file, name) = (id.clone(), file.clone(), name.into());
                    i.make(&Edit::Rename { id, file, name }, 2)
                        .expect("renamed");
                }
                let new = called('b', Some(is), is);
                let edit = match is_replaced {
                    true => Edit::Replace {
                        id,
                        file,
                        new,
                        how: how::UPDATED,
                    },
                    false => Edit::Rewrite { id, file, new },
                };
                let said = i.name_after(&edit);
                i.make(&edit, 3).unwrap_or_else(|e| panic!("{e:?}"));
                assert_eq!(
                    (i.items[0].name.as_str(), said.as_deref()),
                    (then, Some(then))
                );
            }
        }
    }

    /// What the list says of a block does not go into a file for others: that is read from the block itself.
    #[test]
    fn an_exported_list_says_nothing_of_blocks() {
        let mut i = Index::default();
        i.make(&Edit::Keep(block('a', "11")), 1).expect("kept");
        assert!(i.items[0].block.is_some() && i.only(|_| true).items[0].block.is_none());
    }

    /// One can have 8 MB, all together 64, with those in the bin; whoever stores them.
    #[test]
    fn blocks_have_their_room() {
        let of = |digit: char, len: u64| NewItem {
            len,
            ..block(digit, "11")
        };
        let mut i = Index::default();
        assert!(!i.has_room_for(&of('f', MAX_BLOCK + 1)));
        assert_eq!(
            i.clone().make(&Edit::Keep(of('f', MAX_BLOCK + 1)), 1),
            Err(Trouble::NoRoomForBlocks)
        );
        for d in '0'..='7' {
            assert!(i.has_room_for(&of(d, MAX_BLOCK)));
            i.make(&Edit::Keep(of(d, MAX_BLOCK)), 1)
                .unwrap_or_else(|e| panic!("{e:?}"));
        }
        let items = vec![i.items[0].meant()];
        let (how, by) = (how::MOVED, by::PERSON);
        i.make(&Edit::Move { items, how, by }, 2).expect("moved");
        assert!(!i.has_room_for(&of('f', 1)));
        assert_eq!(
            i.clone().make(&Edit::Keep(of('f', 1)), 1),
            Err(Trouble::NoRoomForBlocks)
        );
        // What is there already, in the bin or not, comes back, and anything else has room.
        for d in ['0', '1'] {
            assert!(i.has_room_for(&of(d, MAX_BLOCK)));
            i.make(&Edit::Keep(of(d, MAX_BLOCK)), 3)
                .unwrap_or_else(|e| panic!("{e:?}"));
        }
        i.make(&Edit::Keep(new(MODEL, 'e')), 3).expect("no block");
        assert_eq!(i.kept().count(), 9);
    }

    /// Packs have their own room beside that of the blocks, and as much.
    #[test]
    fn packs_have_their_room() {
        let of = |digit: char, len: u64| NewItem {
            len,
            ..new(PACK, digit)
        };
        let mut i = Index::default();
        let refused = |i: &Index, new: NewItem| {
            assert!(!i.has_room_for(&new));
            i.clone().make(&Edit::Keep(new), 1).err()
        };
        let no_room = Some(Trouble::NoRoomForPacks);
        assert_eq!(refused(&i, of('f', MAX_PACK + 1)), no_room);
        for d in '0'..='7' {
            i.make(&Edit::Keep(of(d, MAX_PACK)), 1)
                .unwrap_or_else(|e| panic!("{e:?}"));
        }
        assert_eq!(i.items[0].id, "pf1");
        let items = vec![i.items[0].meant()];
        let (how, by) = (how::MOVED, by::PERSON);
        i.make(&Edit::Move { items, how, by }, 2).expect("moved");
        assert_eq!(refused(&i, of('f', 1)), no_room, "the bin counts as well");
        i.make(&Edit::Keep(block('e', "11")), 3)
            .expect("blocks have their own");
        i.make(&Edit::Keep(of('0', MAX_PACK)), 3)
            .expect("it is there already");
    }

    /// The version before packs opens the list, says that there are things it does not know, changes something else and writes the list: the packs are still there,
    /// in the library and in the bin, with all that is said of them.
    #[test]
    fn an_older_version_loses_no_pack() {
        use super::super::live;
        let pack = |digit: char| NewItem {
            pack: Some(PackFacts {
                tries: 2469,
                finished: 1005,
                more: Map::new(),
            }),
            on: Some("sta/easy/0".into()),
            ..new(PACK, digit)
        };
        let mut i = Index::default();
        i.make(&Edit::Keep(new(MODEL, 'c')), 1).expect("kept");
        i.make(&Edit::Keep(pack('a')), 1).expect("kept");
        i.make(&Edit::Keep(pack('b')), 2).expect("kept");
        let items = vec![i.items[2].meant()];
        let (how, by) = (how::MOVED, by::PERSON);
        i.make(&Edit::Move { items, how, by }, 3).expect("moved");
        let of = |i: &Index| -> Vec<_> {
            let packs = i.items.iter().filter(|i| i.own_kind() == PACK);
            packs
                .map(|i| (i.meant(), i.kind.clone(), i.pack.clone(), i.on.clone()))
                .collect()
        };
        let before = of(&i);
        assert_eq!(before.len(), 2);
        let old = live::index::Index::parse(&i.to_json());
        let mut old = old.unwrap_or_else(|e| panic!("{e:?}"));
        // It counts what it has no word for, and touches none of it.
        let known = [live::index::GAME, live::index::MODEL, live::index::OTHER];
        let others = old
            .items
            .iter()
            .filter(|i| !known.contains(&i.kind.as_str()));
        assert_eq!(others.count(), 2);
        let (id, file) = i.items[0].meant();
        let name = "My car".into();
        let edit = live::index::Edit::Rename { id, file, name };
        old.apply(&edit, 4).unwrap_or_else(|e| panic!("{e:?}"));
        let back = Index::parse(&old.to_json()).unwrap_or_else(|e| panic!("{e:?}"));
        assert_eq!(of(&back), before);
        assert_eq!(back.items[0].name, "My car");
        assert!(back.items[2].can_come_back());
    }

    /// A block that was filed as "A file" gets its own name, and one that somebody has named keeps that.
    #[test]
    fn a_given_name_stays() {
        for (was, is) in [
            ("A file", "Hill"),
            ("A file 3", "Hill"),
            ("My ramp", "My ramp"),
            ("A file of mine", "A file of mine"),
        ] {
            let mut i = Index::default();
            let other = NewItem {
                name: was.into(),
                ..new(OTHER, 'a')
            };
            i.make(&Edit::Keep(other), 1).expect("kept");
            let (id, file) = i.items[0].meant();
            let block = block('a', "11").block.expect("facts");
            let edit = Edit::Recognise {
                id,
                file,
                kind: BLOCK,
                name: "Hill".into(),
                block,
            };
            i.make(&edit, 2).expect("known");
            assert_eq!(
                (i.items[0].name.as_str(), i.items[0].kind.as_str()),
                (is, BLOCK)
            );
        }
    }

    /// A drive on the solution of a puzzle, and one that was moved to the bin to make room: the version that is live knows neither such a name nor a bin. It opens the
    /// list, changes something and writes it, and both are still there, with where they were driven and with their bytes.
    /// **Not compared,** since that version may drop it: `kind`, `going` and whatever else it does not know in `ghost`.
    #[test]
    fn an_older_version_loses_no_solutions_drive() {
        use super::super::live;
        let on = |digit: char| {
            let print = digit.to_string().repeat(40);
            let facts = format!(
                r#"{{"time":44000,"laps":1,"checkpoints":0,"start":[1,2,3],"track":"{print}","going":0,"kind":"puzzle"}}"#
            );
            NewItem {
                ghost: serde_json::from_str(&facts).expect("facts"),
                on: Some(format!("puz/practice/0/{print}")),
                from: Some(DRIVE),
                by_itself: true,
                ..new(GHOST, digit)
            }
        };
        let mut i = Index::default();
        i.keep(&on('a'), 1);
        i.keep(&on('b'), 2);
        let meant = vec![i.items[1].meant()];
        let bin = Edit::Move {
            items: meant,
            how: how::MOVED,
            by: by::PERSON,
        };
        i.make(&bin, 3).unwrap_or_else(|e| panic!("{e:?}"));
        let of = |i: &Index| -> Vec<_> {
            let one = |i: &Item| {
                let facts = i.ghost.as_ref().map(|g| (g.time, g.track));
                let bytes = (i.file.clone(), i.own_file().to_owned());
                (i.id.clone(), i.kind.clone(), bytes, i.on.clone(), facts)
            };
            i.items.iter().map(one).collect()
        };
        let before = of(&i);
        assert_eq!((before.len(), i.binned().count()), (2, 1));
        let old = live::index::Index::parse(&i.to_json());
        let mut old = old.unwrap_or_else(|e| panic!("{e:?}"));
        let edit = live::index::Edit::Rename {
            id: i.items[0].id.clone(),
            file: i.items[0].file.clone(),
            name: "My line".into(),
        };
        old.apply(&edit, 4).unwrap_or_else(|e| panic!("{e:?}"));
        let back = Index::parse(&old.to_json()).unwrap_or_else(|e| panic!("{e:?}"));
        assert_eq!(of(&back), before);
        assert_eq!(back.items[0].name, "My line");
    }

    /// The list comes from outside: whatever stands there, nothing breaks, and what is not ours stays.
    #[test]
    fn strange_tries_do_no_harm() {
        let edit = Edit::Tries(vec![("sta/practice/0".into(), 2)]);
        for (there, after, tries) in [
            ("7", "7", 0),
            (r#"{"sta/practice/0":"x"}"#, r#"{"sta/practice/0":"x"}"#, 0),
            (r#"{"sta/practice/0":-3}"#, r#"{"sta/practice/0":-3}"#, 0),
            (
                r#"{"sta/practice/0":18446744073709551615}"#,
                r#"{"sta/practice/0":18446744073709551615}"#,
                u64::MAX,
            ),
            (
                r#"{"new":{"a":1}}"#,
                r#"{"new":{"a":1},"sta/practice/0":2}"#,
                2,
            ),
        ] {
            let json = format!(
                r#"{{"format":"tmds-library","version":1,"generation":1,"next":1,"items":[],"tries":{there}}}"#
            );
            let mut i = Index::parse(json.as_bytes()).unwrap_or_else(|e| panic!("{e:?}"));
            i.make(&edit, 2).unwrap_or_else(|e| panic!("{e:?}"));
            assert_eq!(i.tries("sta/practice/0"), tries, "{there}");
            let now: Value = serde_json::from_slice(&i.to_json()).expect("JSON");
            let after: Value = serde_json::from_str(after).expect("JSON");
            assert_eq!(now[TRIES], after, "{there}");
        }
    }

    #[test]
    fn a_list_comes_back_as_it_was() {
        let mut i = Index::default();
        i.keep(&new(GAME, 'a'), 100);
        i.keep(&new("save", 'b'), 101);
        i.keep(&new(MODEL, 'c'), 102);
        let ids: Vec<&str> = i.items.iter().map(|i| i.id.as_str()).collect();
        assert_eq!(ids, ["game1", "s2", "f3"]);
        assert_eq!((i.generation, Index::len_of(i.items.iter())), (102_000, 15));
        let back = Index::parse(&i.to_json()).unwrap_or_else(|e| panic!("{e:?}"));
        // What the last change has added is not stored.
        i.made = None;
        assert!(back == i);
        assert_eq!(back.game().map(|g| g.added), Some(100));
    }

    #[test]
    fn ids_are_never_used_again() {
        let mut i = Index::default();
        i.keep(&new("save", 'a'), 1);
        // The same bytes are not kept twice.
        i.keep(&new("save", 'a'), 2);
        assert_eq!(i.items.len(), 1);
        let hash = "a".repeat(40);
        // Another thing with the same id, or the same bytes under another id, is not what was meant, and that is said.
        assert_eq!(forget(&mut i, "s1", &"b".repeat(40)), Err(Trouble::Changed));
        assert_eq!(forget(&mut i, "s2", &hash), Err(Trouble::Changed));
        assert_eq!(forget(&mut i, "s1", &hash), Ok(()));
        assert!(i.items.is_empty());
        // Under both names that its bytes can have.
        assert_eq!(i.gone, [hash.clone(), bin_name(&hash)]);
        i.keep(&new("save", 'a'), 4);
        assert_eq!(i.items[0].id, "s2");
        assert_eq!(i.gone, [bin_name(&hash)], "it is wanted again");
        // Not even when the counter has been damaged.
        let json = String::from_utf8(i.to_json()).expect("text");
        let json = json.replace("\"next\": 3", "\"next\": 1");
        let mut i = Index::parse(json.as_bytes()).unwrap_or_else(|e| panic!("{e:?}"));
        i.keep(&new("save", 'b'), 5);
        assert_eq!(i.items[1].id, "s3");
    }

    #[test]
    fn a_newer_version_is_the_same_thing() {
        let hash = |c: char| c.to_string().repeat(40);
        let mut i = Index::of([new(SAVE, 'a'), new(SAVE, 'b')], 1);
        let mut newer = new(SAVE, 'c');
        newer.source = Some("0123".into());
        let replace = |id: &str, file: char, new: &NewItem| Edit::Replace {
            id: id.into(),
            file: hash(file),
            new: new.clone(),
            how: how::UPDATED,
        };
        // Not of what it is not any more, nor with the bytes of another.
        assert_eq!(
            i.apply(&replace("s1", 'b', &newer), 5),
            Err(Trouble::Changed)
        );
        assert_eq!(
            i.apply(&replace("s1", 'a', &new(SAVE, 'b')), 5),
            Err(Trouble::Changed)
        );
        assert_eq!(i.apply(&replace("s1", 'a', &newer), 5), Ok(()));
        let s = &i.items[0];
        assert_eq!((s.id.as_str(), s.name.as_str()), ("s1", "a save"));
        assert_eq!((s.added, s.updated), (1, Some(5)));
        assert_eq!(s.source.as_deref(), Some("0123"));
        assert_eq!(i.gone[0], hash('a'));
        // Renamed, it keeps the rest.
        let rename = Edit::Rename {
            id: "s1".into(),
            file: hash('c'),
            name: "Summer".into(),
        };
        assert_eq!(i.apply(&rename, 6), Ok(()));
        assert_eq!((i.items[0].name.as_str(), i.items.len()), ("Summer", 3));
        // What it was is in the bin, behind it, as a thing of its own that says what it was.
        let old = i.items[1].clone();
        assert_eq!((old.id.as_str(), old.name.as_str()), ("s3", "a save"));
        assert_eq!((old.how(), old.own_file()), ("updated", &*hash('a')));
        assert!(old.is_in_bin() && old.is_version_of("s1") && old.added == 1);
        // The old one again: it is wanted, and no longer to be removed. Then the newer one is in the bin, and only that.
        assert_eq!(i.apply(&replace("s1", 'c', &new(SAVE, 'a')), 7), Ok(()));
        assert_eq!(i.gone, [hash('c'), bin_name(&hash('a'))]);
        let ids: Vec<&str> = i.items.iter().map(|i| i.id.as_str()).collect();
        assert_eq!(ids, ["s1", "s4", "s2"]);
        assert_eq!(i.items[1].own_file(), hash('c'));
        assert_eq!(i.apply(&rename, 8), Err(Trouble::Changed));
        let back = Index::parse(&i.to_json()).unwrap_or_else(|e| panic!("{e:?}"));
        assert!(back == i);
    }

    /// Each choice by itself, beside the box and beside what a newer version has put there. Damaged settings never keep anything.
    #[test]
    fn choices_are_kept_beside_the_box() {
        use serde_json::json;
        let names = [
            "keys.horn",
            "smooth",
            "sound.on",
            "sound.volume",
            "effects.engine.on",
        ];
        let names = names.map(str::to_owned);
        let read = |json: &[u8]| chosen(&settings(Some(json)), &names);
        let changes = |all: &[(&str, Option<Value>)]| {
            let all = all.iter().map(|(n, v)| ((*n).to_owned(), v.clone()));
            Setting::Choices(all.collect())
        };
        let mine = changes(&[
            ("keys.horn", Some(json!(["Q"]))),
            ("smooth", Some(true.into())),
            ("effects.engine.on", Some(false.into())),
        ]);
        // As the older versions read it, too.
        let only = settings_with(None, &mine);
        assert_eq!(
            settings(Some(&only)),
            *json!({
                "format": "tmds-settings", "version": 1, "keys": { "horn": ["Q"] }, "smooth": true,
                "effects": { "engine": { "on": false } },
            })
            .as_object()
            .expect("an object")
        );
        assert!(keeps(Some(&only)), "nobody has chosen that");
        let kept = settings_with(Some(&only), &Setting::Keep(true));
        assert!(keeps(Some(&kept)) && read(&kept) == read(&only));
        // One more, and one less. The objects go with the last thing in them.
        let next = changes(&[
            ("sound.volume", Some(json!(0.5))),
            ("effects.engine.on", None),
            ("sound.on", None),
            ("keys.left", None),
        ]);
        let next = settings_with(Some(&kept), &next);
        assert_eq!(read(&next)["sound.volume"], json!(0.5));
        assert_eq!(read(&next).len(), 3);
        assert!(!String::from_utf8_lossy(&next).contains("effects"));
        // The box is unticked: nothing of it stays.
        let off = settings_with(Some(&next), &Setting::Keep(false));
        assert_eq!(settings(Some(&off)).len(), 3, "format, version and the box");
        assert!(!keeps(Some(&off)));

        // What a newer version has written stays where it is, also beside ours.
        let newer = br#"{"format":"tmds-settings","version":2,"view":"Cars","sound":{"music":7,"on":"softly"},"lines":["new"]}"#;
        let both = settings_with(Some(newer), &changes(&[("sound.volume", Some(json!(0.5)))]));
        let both = settings_with(
            Some(&both),
            &changes(&[("sound.volume", None), ("lines.shown", None)]),
        );
        assert_eq!(settings(Some(&both)), settings(Some(newer)));
        for bad in ["", "{", "[]", r#"{"keep":"perhaps"}"#] {
            assert_eq!(read(bad.as_bytes()), Choices::new());
            let now = settings_with(Some(bad.as_bytes()), &mine);
            assert!(!keeps(Some(&now)) && read(&now) == read(&only), "{bad:?}");
        }
    }

    /// Of the settings only the box is left, if somebody has chosen it.
    #[test]
    fn everything_is_forgotten_but_the_box() {
        let left = |json: &str| {
            let left = settings_without_choices(Some(json.as_bytes()));
            left.map(|l| settings(Some(&l)))
        };
        assert_eq!(settings_without_choices(None), None);
        assert_eq!(
            left(r#"{"format":"tmds-settings","version":1,"smooth":true}"#),
            None
        );
        for (keep, more) in [(true, r#","sound":{"on":true}"#), (false, r#","new":1"#)] {
            let json = format!(r#"{{"format":"tmds-settings","version":1,"keep":{keep}{more}}}"#);
            let left = left(&json).expect("the box");
            assert_eq!((left.len(), &left["keep"]), (3, &keep.into()));
        }
        // Damaged: somebody has chosen.
        for bad in ["", "{", "[]", r#"{"keep":"perhaps"}"#] {
            assert_eq!(left(bad).expect("the box")["keep"], false, "{bad:?}");
        }
    }

    #[test]
    fn the_choice_is_kept_beside_the_list() {
        assert!(keeps(None), "ticked before anybody has chosen");
        let off = settings_with(None, &Setting::Keep(false));
        assert!(!keeps(Some(&off)));
        assert_eq!(
            String::from_utf8_lossy(&off),
            "{\n  \"format\": \"tmds-settings\",\n  \"keep\": false,\n  \"version\": 1\n}"
        );
        assert!(keeps(Some(&settings_with(
            Some(&off),
            &Setting::Keep(true)
        ))));
        // Damaged: somebody has chosen, and nobody chooses what is there already.
        for bad in ["", "{", "[]", "\0\0", r#"{"keep":"perhaps"}"#] {
            assert!(!keeps(Some(bad.as_bytes())), "{bad:?}");
        }
        // What a newer version has put there stays.
        let newer = br#"{"format":"tmds-settings","version":2,"view":"Cars"}"#;
        assert!(keeps(Some(newer)));
        let on = settings_with(Some(newer), &Setting::Keep(true));
        let back: Value = serde_json::from_slice(&on).expect("JSON");
        assert_eq!(
            (&back["view"], &back["version"]),
            (&"Cars".into(), &2.into())
        );
        // But not on a shared computer: it can only be something that somebody has chosen.
        let off = settings_with(Some(newer), &Setting::Keep(false));
        assert!(!keeps(Some(&off)) && settings(Some(&off)).len() == 3);
    }

    #[test]
    fn generations_grow_even_when_the_clock_goes_back() {
        let mut i = Index::default();
        i.keep(&new(GAME, 'a'), 1000);
        let first = i.generation;
        i.keep(&new("save", 'b'), 10);
        assert_eq!(i.generation, first + 1);
        // A new list, later: not the old one's number.
        let mut j = Index::default();
        j.keep(&new(GAME, 'a'), 1001);
        assert!(j.generation > i.generation);
    }

    #[test]
    fn what_a_newer_version_wrote_is_kept() {
        let json = format!(
            r#"{{"format":"tmds-library","version":1,"generation":7,"next":9,"looks":{{"a":[1]}},
                "items":[{{"id":"p8","kind":"project","name":"P","file":"{}","len":3,"added":4,"track":"x"}}]}}"#,
            "0".repeat(40)
        );
        let mut i = Index::parse(json.as_bytes()).unwrap_or_else(|e| panic!("{e:?}"));
        i.keep(&new(GAME, 'a'), 1);
        let back: Value = serde_json::from_slice(&i.to_json()).expect("JSON");
        assert_eq!(back["looks"]["a"][0], 1);
        assert_eq!(back["items"][0]["track"], "x");
        assert_eq!(back["items"][1]["id"], "game9");
    }

    #[test]
    fn unusable_lists() {
        let item = |file: &str| {
            format!(
                r#"{{"format":"tmds-library","version":1,"generation":1,"next":2,
                    "items":[{{"id":"s1","kind":"save","name":"n","file":"{file}","len":1,"added":1}}]}}"#
            )
        };
        assert!(Index::parse(item(&"a".repeat(40)).as_bytes()).is_ok());
        // Never the name of a file elsewhere.
        for file in [
            "../../../../../../../../../../../etc/pass",
            "C:/Windows/System32/drivers/etc/hosts000",
            &"A".repeat(40),
            &"a".repeat(39),
            "",
        ] {
            assert_eq!(unusable(&item(file)), Unusable::Damaged, "{file}");
            let gone = format!(r#""gone":["{file}"],"items""#);
            let json = item(&"a".repeat(40)).replace(r#""items""#, &gone);
            assert_eq!(unusable(&json), Unusable::Damaged, "{file}");
        }
        for json in ["", "{", "[]", "{}", r#"{"format":"other","version":1}"#] {
            assert_eq!(unusable(json), Unusable::Damaged, "{json}");
        }
        let twice = item(&"a".repeat(40)).replace("}]}", "}, ") + &item(&"b".repeat(40))[80..];
        assert_eq!(unusable(&twice), Unusable::Damaged);
        // A newer one is told apart, whatever else is in it.
        let newer = r#"{"format":"tmds-library","version":2,"things":"other"}"#;
        assert_eq!(unusable(newer), Unusable::Newer);
    }

    fn hash(c: char) -> String {
        c.to_string().repeat(40)
    }

    fn move_to_bin(i: &mut Index, at: usize, now: u64) -> Result<(), Trouble> {
        let items = vec![i.items[at].meant()];
        let (how, by) = (how::MOVED, by::PERSON);
        i.make(&Edit::Move { items, how, by }, now).map(drop)
    }

    /// Everything that it was, and its place on the list; also what a newer version has written there.
    #[test]
    fn what_was_moved_to_the_bin_comes_back_as_it_was() {
        let mut i = Index::of([new(SAVE, 'a'), new(GHOST, 'b'), new(GHOST, 'c')], 5);
        i.items[1].look = Some(serde_json::json!({ "skin": 3, "tags": ["best"] }));
        i.items[1].on = Some("sta/easy/0".into());
        i.items[1].more.insert("new".into(), 7.into());
        let before = i.items.clone();
        move_to_bin(&mut i, 1, 9).expect("moves");
        let in_bin = i.items[1].clone();
        assert!(in_bin.is_in_bin() && in_bin.kind == "deleted_ghost");
        assert_eq!((in_bin.own_kind(), in_bin.own_file()), (GHOST, &*hash('b')));
        assert_eq!(
            (in_bin.binned_at(), in_bin.how(), in_bin.is_by_program()),
            (9, "moved", false)
        );
        assert_eq!(
            (in_bin.file.clone(), &i.gone),
            (bin_name(&hash('b')), &vec![hash('b')])
        );
        // Nobody finds it who does not look into the bin.
        assert!(i.with_file(&hash('b')).is_none() && i.kept().count() == 2);
        assert_eq!(
            i.binned_with(&hash('b')).map(|i| i.id.as_str()),
            Some("gf2")
        );
        // Moved once more, by a window that has not seen it: nothing more happens.
        let again = Edit::Move {
            items: vec![("gf2".into(), hash('b'))],
            how: how::UNDONE,
            by: by::PERSON,
        };
        assert_eq!(i.apply(&again, 10), Ok(()));
        assert!(i.items[1] == in_bin);
        // Over the disk and back.
        let mut i = Index::parse(&i.to_json()).unwrap_or_else(|e| panic!("{e:?}"));
        let names = i
            .make(&Edit::PutBack(vec![in_bin.meant()]), 11)
            .expect("back");
        assert_eq!(names, [(bin_name(&hash('b')), hash('b'))]);
        assert_eq!(i.items[1].put_back, Some(11), "whoever tidies up spares it");
        i.items[1].put_back = None;
        assert!(i.items == before, "it is as it was");
        assert_eq!(i.gone, [bin_name(&hash('b'))]);
        // Another window has put it back meanwhile, or deleted it.
        assert_eq!(i.apply(&Edit::PutBack(vec![in_bin.meant()]), 12), Ok(()));
        i.apply(&Edit::Delete(vec![before[1].meant()]), 13)
            .expect("goes");
        let gone = i.apply(&Edit::PutBack(vec![in_bin.meant()]), 14);
        assert_eq!(gone, Err(Trouble::Changed));
        // The game never goes there, nor what is not as it was meant.
        let mut i = Index::of([new(GAME, 'a'), new(GHOST, 'b')], 1);
        assert_eq!(move_to_bin(&mut i, 0, 2), Err(Trouble::Changed));
        let other = Edit::Move {
            items: vec![("gf2".into(), hash('c'))],
            how: how::MOVED,
            by: by::PERSON,
        };
        assert_eq!(i.apply(&other, 2), Err(Trouble::Changed));
    }

    /// Bytes go only when no entry names them any more, in whichever order the two are deleted.
    #[test]
    fn shared_bytes_outlive_one_of_two() {
        let twice = || {
            let mut i = Index::of([new(GHOST, 'a')], 1);
            move_to_bin(&mut i, 0, 2).expect("moves");
            // An older version keeps the same file as a new thing, which it does not find in the bin.
            let next = Item {
                id: "gf2".into(),
                kind: GHOST.into(),
                file: hash('a'),
                bin: None,
                ..i.items[0].clone()
            };
            i.items.push(next);
            i.gone.clear();
            i
        };
        let bin = bin_name(&hash('a'));
        for first in [0, 1] {
            let mut i = twice();
            move_to_bin(&mut i, 1, 3).expect("moves, too");
            assert_eq!(
                (i.items.len(), &i.gone),
                (2, &vec![hash('a')]),
                "both rows stay"
            );
            assert!(i.items.iter().all(|i| i.file == bin));
            assert_eq!(Index::len_of(i.items.iter()), 5, "the bytes are there once");
            i.gone.clear();
            i.make(&Edit::Delete(vec![i.items[first].meant()]), 4)
                .expect("goes");
            assert_eq!(i.items.len(), 1);
            assert!(!i.gone.contains(&bin), "the other one has them");
            // And that one can still come back, or go.
            let mut back = i.clone();
            back.make(&Edit::PutBack(vec![i.items[0].meant()]), 5)
                .expect("back");
            assert_eq!(
                (back.items[0].file.clone(), &back.gone),
                (hash('a'), &vec![bin.clone()])
            );
            i.make(&Edit::Delete(vec![i.items[0].meant()]), 5)
                .expect("goes");
            i.gone.sort();
            assert_eq!(i.gone, [bin.clone(), hash('a')]);
        }
        // Put back while the same one is in the library: both stay as they are.
        let mut i = twice();
        let before = i.items.clone();
        let names = i
            .make(&Edit::PutBack(vec![i.items[0].meant()]), 4)
            .expect("nothing");
        assert!(names.is_empty() && i.items == before && i.gone.is_empty());
        // One of two in the bin comes back: the bytes keep their other name for the one that stays.
        move_to_bin(&mut i, 1, 5).expect("moves");
        i.gone.clear();
        i.make(&Edit::PutBack(vec![i.items[0].meant()]), 6)
            .expect("back");
        assert_eq!(
            (i.items[0].file.clone(), i.items[1].file.clone()),
            (hash('a'), bin)
        );
        assert!(i.gone.is_empty());
    }

    /// The same file again is the thing in the bin, with its name; and it is wanted, so nothing of it is removed.
    #[test]
    fn keeping_what_is_in_the_bin_puts_it_back() {
        let mut i = Index::of([new(GHOST, 'a'), new(GHOST, 'b')], 1);
        i.items[0].name = "Mine".into();
        let before = i.items.clone();
        move_to_bin(&mut i, 0, 2).expect("moves");
        i.make(&Edit::Keep(new(GHOST, 'a')), 3).expect("kept");
        assert_eq!(i.gone, [bin_name(&hash('a'))]);
        assert!(i.items[0].unmarked() == before[0] && i.items[1..] == before[1..]);
        assert_eq!(i.made, None, "it is nothing new");
        i.make(&Edit::Keep(new(GHOST, 'c')), 4).expect("kept");
        assert_eq!(i.made.as_deref(), Some("gf3"));
    }

    /// Deleting means what was in the question, and nothing that has come in or changed since.
    #[test]
    fn deleting_takes_only_what_was_meant() {
        let mut i = Index::of(['a', 'b', 'c', 'd'].map(|c| new(GHOST, c)), 1);
        for at in 0..3 {
            move_to_bin(&mut i, at, 2).expect("moves");
        }
        let asked: Vec<Meant> = i.items[..3].iter().map(Item::meant).collect();
        i.make(&Edit::PutBack(vec![asked[1].clone()]), 3)
            .expect("back");
        move_to_bin(&mut i, 3, 3).expect("moves");
        i.gone.clear();
        i.make(&Edit::Delete(asked), 4).expect("goes");
        let left: Vec<&str> = i.items.iter().map(|i| i.id.as_str()).collect();
        assert_eq!(left, ["gf2", "gf4"]);
        let gone = ['a', 'c'].map(|c| [bin_name(&hash(c)), hash(c)]);
        assert_eq!(i.gone, gone.concat());
    }

    /// As many as there is room for come back, and the rest stays where it is. Nor are there more saves than can be open.
    #[test]
    fn no_more_come_back_than_there_is_room_for() {
        for (kind, most) in [(GHOST, MAX_KEPT), (SAVE, MAX_SAVES)] {
            let named = |n: usize| NewItem {
                file: bin_name(&n.to_string()),
                ..new(kind, 'a')
            };
            let mut i = Index::of((0..most + 1).map(named), 1);
            for at in 0..3 {
                move_to_bin(&mut i, at, 2).expect("moves");
            }
            let all = i.items[..3].iter().map(Item::meant).collect();
            let names = i.make(&Edit::PutBack(all), 3).expect("some");
            assert_eq!((names.len(), i.kept().count()), (2, most));
            assert!(
                i.items[2].is_in_bin(),
                "the last of those that were asked for"
            );
        }
    }

    /// The store writes down whoever it is told, and a version of a save says of which.
    #[test]
    fn it_is_stored_who_it_was() {
        let mut i = Index::of([new(GHOST, 'a')], 1);
        let items = vec![i.items[0].meant()];
        let (how, by) = (how::MOVED, by::PROGRAM);
        i.make(&Edit::Move { items, how, by }, 2).expect("moves");
        let i = Index::parse(&i.to_json()).unwrap_or_else(|e| panic!("{e:?}"));
        assert!(i.items[0].is_by_program());
    }

    /// Nobody can make a path, or the bytes of another thing, out of what an entry in the bin says.
    #[test]
    fn a_forged_entry_in_the_bin_goes_nowhere() {
        for was in ["../../x", &hash('c'), &"A".repeat(40), ""] {
            let mut i = Index::of([new(GHOST, 'a')], 1);
            move_to_bin(&mut i, 0, 2).expect("moves");
            if let Some(bin) = &mut i.items[0].bin {
                bin["was"] = was.into();
            }
            let back = Edit::PutBack(vec![i.items[0].meant()]);
            assert_eq!(i.clone().make(&back, 3), Err(Trouble::Damaged), "{was}");
            assert!(i.binned_with(was).is_none());
        }
        // One without anything, or with something else in its place, is still a list.
        for bin in [
            "null",
            "5",
            "{}",
            r#"{"since":"x","how":1,"by":[],"was":7}"#,
        ] {
            let json = format!(
                r#"{{"format":"tmds-library","version":1,"generation":1,"next":2,
                    "items":[{{"id":"gf1","kind":"deleted_ghost","name":"n","file":"{}","len":1,"added":1,"bin":{bin}}}]}}"#,
                hash('a')
            );
            let i = Index::parse(json.as_bytes()).unwrap_or_else(|e| panic!("{e:?} {bin}"));
            assert_eq!((i.items[0].binned_at(), i.items[0].how()), (0, ""));
        }
    }

    /// Nothing is added beyond 3.5 MB or 5,000 things, or a thousand that are kept. The way into the bin works up to 3.9 MB, and deleting always.
    #[test]
    fn a_list_does_not_grow_for_ever() {
        let named = |n: usize, name: &str| {
            let mut new = new(GHOST, 'a');
            new.file = bin_name(&n.to_string());
            new.name = name.into();
            new
        };
        let of = |n: usize, name: &str| {
            let mut i = Index::default();
            (0..n).for_each(|k| i.add(&named(k, name), 1));
            i
        };
        let add = |i: &Index| {
            i.clone()
                .make(&Edit::Keep(named(1 << 20, "x")), 2)
                .map(drop)
        };
        let mut i = of(MAX_KEPT - 1, "x");
        assert!(!i.is_full() && add(&i).is_ok());
        i.add(&named(1 << 19, "x"), 1);
        assert!(i.is_full());
        assert_eq!(add(&i), Err(Trouble::TooMany));
        // Something in the bin makes room.
        move_to_bin(&mut i, 0, 2).expect("moves");
        assert!(!i.is_full() && add(&i).is_ok());
        // All in the bin: then their number counts.
        let mut i = of(MAX_ITEMS - 1, "x");
        for at in 0..i.items.len() {
            i.put_into_bin(at, how::MOVED, by::PERSON, 2);
        }
        assert!(add(&i).is_ok());
        i.add(&named(1 << 19, "x"), 1);
        assert!(i.is_full() && add(&i) == Err(Trouble::TooMany));
        // The length: names of 3,000 letters stand for everything that can be in an entry.
        let long = |bytes: usize| {
            let mut i = of(990, "");
            let each = (bytes - i.to_json().len()) / 990;
            i.items.iter_mut().for_each(|i| i.name = "x".repeat(each));
            assert!(i.to_json().len().abs_diff(bytes) < 1000);
            i
        };
        assert!(add(&long(3_490_000)).is_ok());
        let mut i = long(3_600_000);
        assert_eq!(add(&i), Err(Trouble::TooMany));
        move_to_bin(&mut i, 0, 2).expect("moves");
        let mut i = long(3_905_000);
        assert_eq!(move_to_bin(&mut i.clone(), 0, 2), Err(Trouble::TooMany));
        let delete = Edit::Delete(vec![i.items[0].meant()]);
        i.make(&delete, 2).expect("always");
        // What is written is always a list for the versions before this one, too.
        const { assert!((MAX_TO_CHANGE as u64) < MAX_INDEX_LEN) };
    }

    /// How a ghost looks could not be stored in time, and it is in the bin by now: it comes back with that all the same.
    #[test]
    fn late_looks_reach_the_bin() {
        let mut i = Index::of([new(GHOST, 'a')], 1);
        move_to_bin(&mut i, 0, 2).expect("moves");
        let look = Some(serde_json::json!({ "skin": 3 }));
        let edit = Edit::Look(vec![(hash('a'), look.clone())]);
        i.make(&edit, 3).expect("looks");
        i.make(&Edit::PutBack(vec![i.items[0].meant()]), 4)
            .expect("back");
        assert!(i.items[0].look == look && !i.items[0].is_in_bin());
    }

    #[test]
    fn looks_stay_here_and_leave_no_trace() {
        let mut i = Index::of([new(GHOST, 'a'), new(GHOST, 'b')], 1);
        let plain = i.to_json();
        assert!(!String::from_utf8_lossy(&plain).contains("look"));
        let file = "a".repeat(40);
        let look = serde_json::json!({ "skin": 3 });
        let edit = Edit::Look(vec![
            (file.clone(), Some(look.clone())),
            ("c".repeat(40), Some(look.clone())),
        ]);
        i.apply(&edit, 2).expect("whoever is gone is left out");
        assert_eq!(i.items.len(), 2);
        let again = Index::parse(&i.to_json()).unwrap_or_else(|_| panic!("the same version"));
        assert_eq!(again.items[0].look, Some(look));
        // What is passed on does not have it.
        assert!(!String::from_utf8_lossy(&again.only(|_| true).to_json()).contains("look"));
        i.apply(&Edit::Look(vec![(file, None)]), 3).expect("goes");
        assert!(!String::from_utf8_lossy(&i.to_json()).contains("look"));
    }
}
