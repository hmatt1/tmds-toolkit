//! A tab that is hidden or closed: tracks that are built here and are not in the library as they are now are put where a browser keeps them at once
//! (`library/left_tracks.rs`). No frame comes any more then, and the database answers too late. Finished drives have the same for themselves.
//!
//! Each window has its own place. If this one comes back, it goes on storing, and empties its place when everything is written. If not, the next visit
//! finds it.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::rc::Rc;

use tmds_session::Studio;
use wasm_bindgen::JsCast as _;
use wasm_bindgen::closure::Closure;

use crate::library::index::Meant;
use crate::library::left_tracks::{self, LeftTrack};

const PLACE: &str = "tmds-toolkit.tracks.";

type Bases = BTreeMap<u32, Option<Meant>>;

fn storage() -> Option<web_sys::Storage> {
    web_sys::window()?.local_storage().ok()?
}

fn places(storage: &web_sys::Storage) -> Vec<String> {
    let all = (0..storage.length().unwrap_or(0)).filter_map(|i| storage.key(i).ok().flatten());
    all.filter(|k| k.starts_with(PLACE)).collect()
}

pub struct Goes {
    own: Rc<str>,
    /// Something is in it.
    is_used: Rc<Cell<bool>>,
    /// What the library has of each track.
    bases: Rc<RefCell<Bases>>,
    /// Those of others that were read, with what was in them: they are emptied when their tracks are written.
    others: Vec<(String, String)>,
    was_read: bool,
    listener: Option<Closure<dyn FnMut(web_sys::Event)>>,
}

impl Goes {
    pub fn new(studio: Studio) -> Self {
        let number = (web_sys::js_sys::Math::random() * 1e15) as u64;
        let own: Rc<str> = format!("{PLACE}{number}").into();
        let mut goes = Self {
            own: Rc::clone(&own),
            is_used: Rc::default(),
            bases: Rc::default(),
            others: Vec::new(),
            was_read: false,
            listener: None,
        };
        let Some(window) = web_sys::window() else {
            return goes;
        };
        let Some(document) = window.document() else {
            return goes;
        };
        let page = document.clone();
        let (is_used, bases) = (Rc::clone(&goes.is_used), Rc::clone(&goes.bases));
        let listener = Closure::<dyn FnMut(web_sys::Event)>::new(move |e: web_sys::Event| {
            // The same for a tab that is shown again: then there is nothing to do. One that goes need not have been hidden before.
            if e.type_() == "visibilitychange" && !page.hidden() {
                return;
            }
            let Ok(bases) = bases.try_borrow() else {
                return;
            };
            let files = studio.tracks_not_stored();
            let one = |(n, bytes): (u32, Vec<u8>)| LeftTrack {
                base: bases.get(&n).cloned().flatten(),
                bytes,
            };
            let all: Vec<LeftTrack> = files.into_iter().map(one).collect();
            let Some(storage) = storage().filter(|_| !all.is_empty()) else {
                return;
            };
            is_used.set(true);
            if storage.set_item(&own, &left_tracks::to_text(&all)).is_err() {
                log::warn!("the browser does not keep what is not stored yet");
            }
        });
        let f = listener.as_ref().unchecked_ref();
        // A tab that is closed is hidden first, but not in every browser.
        let is_there = document
            .add_event_listener_with_callback("visibilitychange", f)
            .and(window.add_event_listener_with_callback("pagehide", f));
        if is_there.is_err() {
            log::warn!("the browser does not tell when the page goes");
        }
        goes.listener = Some(listener);
        goes
    }

    pub fn tell(&mut self, bases: Bases) {
        self.bases.replace(bases);
    }

    /// Everything is written: the places are emptied, but for one in which another tab has left more since.
    pub fn nothing_is_left(&mut self) {
        // Asked in every frame.
        if !self.is_used.replace(false) && self.others.is_empty() {
            return;
        }
        let Some(storage) = storage() else { return };
        for (place, was) in self.others.drain(..) {
            if storage.get_item(&place).ok().flatten().as_ref() == Some(&was) {
                let _ = storage.remove_item(&place);
            }
        }
        let _ = storage.remove_item(&self.own);
    }

    /// What other windows have not written, once. One of them may still be open: the same bytes are only stored once.
    pub fn left_by_others(&mut self) -> Vec<LeftTrack> {
        if std::mem::replace(&mut self.was_read, true) {
            return Vec::new();
        }
        let Some(storage) = storage() else {
            return Vec::new();
        };
        let mut all = Vec::new();
        for place in places(&storage) {
            let text = storage.get_item(&place).ok().flatten();
            // What a newer version has left stays where it is.
            if let Some(text) = text
                && let Some(tracks) = left_tracks::from_text(&text)
            {
                all.extend(tracks);
                self.others.push((place, text));
            }
        }
        all
    }

    /// Everything is forgotten, whoever has put it there.
    pub fn forget(&mut self) {
        self.others.clear();
        if let Some(storage) = storage() {
            for place in places(&storage) {
                let _ = storage.remove_item(&place);
            }
        }
    }
}

impl Drop for Goes {
    fn drop(&mut self) {
        let (Some(window), Some(l)) = (web_sys::window(), &self.listener) else {
            return;
        };
        let f = l.as_ref().unchecked_ref();
        let _ = window.remove_event_listener_with_callback("pagehide", f);
        if let Some(document) = window.document() {
            let _ = document.remove_event_listener_with_callback("visibilitychange", f);
        }
    }
}
