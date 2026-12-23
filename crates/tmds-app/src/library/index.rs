//! The list of what the library keeps (`docs/studio/library.md` §7.4), the same for a folder and a browser. Pure: it touches no
//! storage.
//!
//! It is ours, but it comes from outside all the same: somebody may have edited it, or a disk may have damaged it. So everything in
//! it is checked when it is read, above all [`Item::file`], which becomes the name of a file.
//!
//! No type here has `Debug`: names can be personal, and nothing may print them by accident.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

pub const FORMAT: &str = "tmds-library";
/// Newer ones are left alone.
const VERSION: u64 = 1;
/// A list with a thousand items has 200 KB.
pub const MAX_INDEX_LEN: u64 = 4 << 20;

/// [`Item::kind`] of the game. The kinds of a newer version are kept as they are, and only counted.
pub const GAME: &str = "game";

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

    /// Adds an item. `now`: in seconds since 1970. What is there already, by its bytes, stays as it is.
    pub fn keep(&mut self, new: &NewItem, now: u64) {
        self.changed(now);
        self.gone.retain(|g| *g != new.file);
        if self.items.iter().any(|i| i.file == new.file) {
            return;
        }
        let number = self.next;
        self.next += 1;
        // As in docs/studio/session.md §2. There is one game, and no letter for it.
        let id = match new.kind {
            GAME => format!("{GAME}{number}"),
            "save" => format!("s{number}"),
            _ => format!("f{number}"),
        };
        self.items.push(Item {
            id,
            kind: new.kind.into(),
            name: new.name.clone(),
            file: new.file.clone(),
            len: new.len,
            added: now,
            more: Map::new(),
        });
    }

    /// Takes an item out; its file is in [`Index::gone`] from then on. Both have to fit, so that a window that has not noticed a change never forgets another thing.
    pub fn forget(&mut self, id: &str, file: &str, now: u64) -> bool {
        let before = self.items.len();
        self.items.retain(|i| !(i.id == id && i.file == file));
        let gone = self.items.len() < before;
        if gone {
            self.changed(now);
            self.gone.push(file.into());
        }
        gone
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
        }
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
        i.keep(&new("model", 'c'), 102);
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
        // Another thing with the same id, or the same bytes under another id, is not what was meant.
        assert!(!i.forget("s1", &"b".repeat(40), 3) && !i.forget("s2", &hash, 3));
        assert!(i.forget("s1", &hash, 3) && i.items.is_empty());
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
}
