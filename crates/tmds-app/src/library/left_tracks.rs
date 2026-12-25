//! Tracks that were not stored when their game was closed, or when a browser's tab went, and how they are written down for the next visit.

use std::marker::PhantomData;

use serde::{Deserialize, Serialize};

use super::index::Meant;

/// The form of the text. One of a newer version is left alone.
const FORM: u32 = 1;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LeftTrack {
    /// Its thing in the library, with the bytes that it was built on.
    pub base: Option<Meant>,
    pub bytes: Vec<u8>,
}

#[derive(Serialize, Deserialize)]
struct Text {
    form: u32,
    tracks: Vec<One>,
}

/// What a window leaves behind for the next visit.
pub trait Left: Sized {
    /// Before the names of their places.
    const PLACE: &'static str;
    fn to_text(all: &[Self]) -> String;
    /// `None`: it is not ours, or of a newer version. Whether each can be used is seen when it is opened.
    fn from_text(text: &str) -> Option<Vec<Self>>;
}

/// The file of a track is text itself.
#[derive(Serialize, Deserialize)]
struct One {
    base: Option<Meant>,
    file: String,
}

impl Left for LeftTrack {
    const PLACE: &'static str = "tmds-toolkit.tracks.";

    fn to_text(all: &[LeftTrack]) -> String {
        let one = |t: &LeftTrack| One {
            base: t.base.clone(),
            file: String::from_utf8_lossy(&t.bytes).into_owned(),
        };
        let text = Text {
            form: FORM,
            tracks: all.iter().map(one).collect(),
        };
        serde_json::to_string(&text).unwrap_or_default()
    }

    fn from_text(text: &str) -> Option<Vec<LeftTrack>> {
        let text: Text = serde_json::from_str(text).ok()?;
        let one = |o: One| LeftTrack {
            base: o.base,
            bytes: o.file.into_bytes(),
        };
        let all = text.tracks.into_iter().map(one);
        (text.form == FORM).then(|| all.collect())
    }
}

/// What a browser has for a page at once (`localStorage`), and a test in a map.
pub trait Shelf {
    fn names(&self) -> Vec<String>;
    fn get(&self, name: &str) -> Option<String>;
    /// Whether there was room.
    fn set(&mut self, name: &str, text: &str) -> bool;
    fn remove(&mut self, name: &str);
}

/// Where the windows put their tracks aside, or their blocks: each has a place of its own. If a window comes back, it goes on storing, and empties its place when
/// everything is written. If not, the next visit finds it.
#[cfg_attr(not(any(test, target_arch = "wasm32")), allow(dead_code))]
#[derive(Debug)]
pub struct Places<T> {
    own: String,
    /// Something is in it.
    is_used: bool,
    /// Those of others that were read, with what was in them: they are emptied when their tracks are written.
    others: Vec<(String, String)>,
    was_read: bool,
    of: PhantomData<T>,
}

#[cfg_attr(not(any(test, target_arch = "wasm32")), allow(dead_code))]
impl<T: Left> Places<T> {
    /// `number`: any one that no other window has.
    pub fn new(number: u64) -> Self {
        Self {
            own: format!("{}{number}", T::PLACE),
            is_used: false,
            others: Vec::new(),
            was_read: false,
            of: PhantomData,
        }
    }

    /// The window goes. Whether there was room for what it leaves, if it leaves anything.
    pub fn leave(&mut self, shelf: &mut impl Shelf, all: &[T]) -> bool {
        if all.is_empty() {
            return true;
        }
        let has_room = shelf.set(&self.own, &T::to_text(all));
        // What was there from before stays, if there was no room.
        self.is_used |= has_room;
        has_room
    }

    /// Everything is written: the places are emptied, but for one in which another window has left more since.
    pub fn nothing_is_left(&mut self, shelf: &mut impl Shelf) {
        // Asked in every frame.
        if !std::mem::take(&mut self.is_used) && self.others.is_empty() {
            return;
        }
        for (place, was) in self.others.drain(..) {
            if shelf.get(&place).as_ref() == Some(&was) {
                shelf.remove(&place);
            }
        }
        shelf.remove(&self.own);
    }

    /// What other windows have not written, once. One of them may still be open: the same bytes are only stored once.
    pub fn left_by_others(&mut self, shelf: &impl Shelf) -> Vec<T> {
        if std::mem::replace(&mut self.was_read, true) {
            return Vec::new();
        }
        let mut all = Vec::new();
        for place in places(shelf, T::PLACE) {
            // What a newer version has left stays where it is.
            if let Some(text) = shelf.get(&place)
                && let Some(tracks) = T::from_text(&text)
            {
                all.extend(tracks);
                self.others.push((place, text));
            }
        }
        all
    }

    /// Everything is forgotten, whoever has put it there.
    pub fn forget(&mut self, shelf: &mut impl Shelf) {
        (self.is_used, self.others) = (false, Vec::new());
        for place in places(shelf, T::PLACE) {
            shelf.remove(&place);
        }
    }
}

fn places(shelf: &impl Shelf, before: &str) -> Vec<String> {
    let mut all = shelf.names();
    all.retain(|k| k.starts_with(before));
    all
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;

    #[derive(Default)]
    struct Map(BTreeMap<String, String>, bool);

    impl Shelf for Map {
        fn names(&self) -> Vec<String> {
            self.0.keys().cloned().collect()
        }
        fn get(&self, name: &str) -> Option<String> {
            self.0.get(name).cloned()
        }
        fn set(&mut self, name: &str, text: &str) -> bool {
            if !self.1 {
                self.0.insert(name.into(), text.into());
            }
            !self.1
        }
        fn remove(&mut self, name: &str) {
            self.0.remove(name);
        }
    }

    fn track(n: u8) -> LeftTrack {
        LeftTrack {
            base: None,
            bytes: format!("{{\"n\":{n}}}").into_bytes(),
        }
    }

    #[test]
    fn a_window_that_goes_leaves_its_tracks_for_the_next() {
        let mut shelf = Map::default();
        shelf.set("somebody else's", "{}");
        let (mut a, mut b) = (Places::new(1), Places::new(2));
        assert!(a.leave(&mut shelf, &[]) && b.leave(&mut shelf, &[]));
        assert_eq!(shelf.0.len(), 1, "nothing to leave, nothing written");
        a.leave(&mut shelf, &[track(1), track(2)]);
        b.leave(&mut shelf, &[track(3)]);
        // It was only hidden, and has written everything since.
        b.nothing_is_left(&mut shelf);
        let mut c = Places::<LeftTrack>::new(3);
        assert_eq!(c.left_by_others(&shelf), [track(1), track(2)]);
        assert_eq!(c.left_by_others(&shelf), [], "once");
        assert_eq!(shelf.0.len(), 2, "it stays until all of it is written");
        // The one that has left it comes back, and leaves more: that is not lost.
        a.leave(&mut shelf, &[track(4)]);
        c.nothing_is_left(&mut shelf);
        assert_eq!(
            Places::<LeftTrack>::new(4).left_by_others(&shelf),
            [track(4)]
        );
        // Without room what was there stays there.
        shelf.1 = true;
        assert!(!a.leave(&mut shelf, &[track(5)]));
        assert_eq!(
            Places::<LeftTrack>::new(5).left_by_others(&shelf),
            [track(4)]
        );
        shelf.1 = false;
        // Of a newer version, and what is not ours.
        shelf.set("tmds-toolkit.tracks.9", "{\"form\":2,\"tracks\":[]}");
        let mut d = Places::<LeftTrack>::new(6);
        d.left_by_others(&shelf);
        d.nothing_is_left(&mut shelf);
        assert_eq!(shelf.names(), ["somebody else's", "tmds-toolkit.tracks.9"]);
        d.forget(&mut shelf);
        assert_eq!(shelf.names(), ["somebody else's"]);
    }

    #[test]
    fn what_is_left_is_read_again() {
        let all = vec![
            LeftTrack {
                base: Some(("tf4".into(), "ab".repeat(20))),
                bytes: "{\"name\":\"\u{e4}h \\\"x\\\"\"}".into(),
            },
            LeftTrack {
                base: None,
                bytes: b"{}".to_vec(),
            },
        ];
        assert_eq!(LeftTrack::from_text(&LeftTrack::to_text(&all)), Some(all));
        for bad in ["", "[]", "{\"form\":2,\"tracks\":[]}", "{\"form\":1}"] {
            assert_eq!(LeftTrack::from_text(bad), None, "{bad}");
        }
    }
}
