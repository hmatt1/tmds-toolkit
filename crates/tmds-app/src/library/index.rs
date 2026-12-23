//! The list of what the library keeps (`docs/studio/library.md` §7.4), the same for a folder and a browser. Pure: it touches no
//! storage.
//!
//! It is ours, but it comes from outside all the same: somebody may have edited it, or a disk may have damaged it. So everything in
//! it is checked when it is read, above all [`Item::file`], which becomes the name of a file.
//!
//! No type here has `Debug`: names can be personal, and nothing may print them by accident.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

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

/// How somebody likes to drive: the keys that are not the usual ones, as `tmds_session::Keys::chosen` has them, and the smoother picture.
/// Whoever uses the keys checks them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Driving {
    pub keys: Map<String, Value>,
    pub smooth: bool,
}

/// What the settings say about that. What cannot be read is as if nobody had chosen.
pub fn driving(settings: Option<&[u8]>) -> Driving {
    let all = settings.and_then(|json| serde_json::from_slice::<Map<String, Value>>(json).ok());
    let all = all.unwrap_or_default();
    let keys = all.get("keys").and_then(Value::as_object);
    Driving {
        keys: keys.cloned().unwrap_or_default(),
        smooth: all.get("smooth") == Some(&Value::Bool(true)),
    }
}

/// A choice that is remembered.
#[derive(Clone, Debug, PartialEq)]
pub enum Setting {
    Keep(bool),
    Driving(Driving),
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
    all.entry("version").or_insert_with(|| 1.into());
    all.insert("format".into(), "tmds-settings".into());
    match choice {
        Setting::Keep(keep) => {
            all.insert("keep".into(), (*keep).into());
        }
        // As usual: nothing has to be said.
        Setting::Driving(d) => {
            all.remove("keys");
            all.remove("smooth");
            if !d.keys.is_empty() {
                all.insert("keys".into(), d.keys.clone().into());
            }
            if d.smooth {
                all.insert("smooth".into(), true.into());
            }
        }
    }
    serde_json::to_vec_pretty(&all).unwrap_or_default()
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

    /// The keys and the box do not disturb each other, and damaged settings never keep anything.
    #[test]
    fn how_somebody_drives_is_kept_beside_it() {
        let mine = Driving {
            keys: Map::from_iter([("horn".to_owned(), serde_json::json!(["Q"]))]),
            smooth: true,
        };
        let set =
            |old: Option<&[u8]>, d: &Driving| settings_with(old, &Setting::Driving(d.clone()));
        let both = set(Some(&settings_with(None, &Setting::Keep(false))), &mine);
        assert!(!keeps(Some(&both)) && driving(Some(&both)) == mine);
        let kept = settings_with(Some(&both), &Setting::Keep(true));
        assert!(keeps(Some(&kept)) && driving(Some(&kept)) == mine);
        // Without a choice about keeping, there is still none.
        let only = set(None, &mine);
        assert!(keeps(Some(&only)) && !String::from_utf8_lossy(&only).contains("keep"));
        // As usual again: nothing of it is left.
        let usual = set(Some(&only), &Driving::default());
        assert_eq!(driving(Some(&usual)), Driving::default());
        assert!(!String::from_utf8_lossy(&usual).contains("horn"));
        for bad in ["", "{", "[]", r#"{"keep":"perhaps"}"#] {
            assert_eq!(driving(Some(bad.as_bytes())), Driving::default());
            let now = set(Some(bad.as_bytes()), &mine);
            assert!(!keeps(Some(&now)) && driving(Some(&now)) == mine, "{bad:?}");
        }
        assert_eq!(
            driving(Some(br#"{"keys":7,"smooth":"yes"}"#)),
            Driving::default()
        );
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
        let off = settings_with(Some(newer), &Setting::Keep(false));
        let back: Value = serde_json::from_slice(&off).expect("JSON");
        assert_eq!(
            (&back["view"], &back["version"]),
            (&"Cars".into(), &2.into())
        );
        assert!(!keeps(Some(&off)));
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
