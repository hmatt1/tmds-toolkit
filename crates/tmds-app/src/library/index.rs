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
            on: None,
            look: None,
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

    #[test]
    fn a_list_comes_back_as_it_was() {
        let mut i = Index::default();
        i.keep(&new(GAME, 'a'), 100);
        i.keep(&new("save", 'b'), 101);
        i.keep(&new(MODEL, 'c'), 102);
        let ids: Vec<&str> = i.items.iter().map(|i| i.id.as_str()).collect();
        assert_eq!(ids, ["game1", "s2", "f3"]);
        assert_eq!((i.generation, i.len()), (102_000, 15));
        let back = Index::parse(&i.to_json()).unwrap_or_else(|e| panic!("{e:?}"));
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
        assert_eq!(i.gone, [hash]);
        i.keep(&new("save", 'a'), 4);
        assert_eq!(i.items[0].id, "s2");
        assert!(i.gone.is_empty(), "it is wanted again");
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
        assert_eq!(
            (s.source.as_deref(), &i.gone),
            (Some("0123"), &vec![hash('a')])
        );
        // Renamed, it keeps the rest.
        let rename = Edit::Rename {
            id: "s1".into(),
            file: hash('c'),
            name: "Summer".into(),
        };
        assert_eq!(i.apply(&rename, 6), Ok(()));
        assert_eq!((i.items[0].name.as_str(), i.items.len()), ("Summer", 2));
        // The old one again: it is wanted, and no longer to be removed.
        assert_eq!(i.apply(&replace("s1", 'c', &new(SAVE, 'a')), 7), Ok(()));
        assert_eq!(i.gone, [hash('c')]);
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
