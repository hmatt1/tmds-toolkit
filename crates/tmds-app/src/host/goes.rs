//! A tab that is hidden or closed: a finished drive at the wheel is handed over as it is, and what is not in the library yet is put where a browser keeps it
//! at once (`library/left.rs`). No frame comes any more then, and the database answers too late.
//!
//! Each window has its own place, so that two do not write over each other. If this one comes back, it goes on storing, and empties its place when
//! everything is written. If not, the next visit finds it.

use std::cell::Cell;
use std::rc::Rc;

use tmds_core::tracks::TrackSource;
use tmds_session::Studio;
use wasm_bindgen::JsCast as _;
use wasm_bindgen::closure::Closure;

use crate::library::left;

const PLACE: &str = "tmds-toolkit.finished.";

fn storage() -> Option<web_sys::Storage> {
    web_sys::window()?.local_storage().ok()?
}

/// The places that there are.
fn places(storage: &web_sys::Storage) -> Vec<String> {
    let all = (0..storage.length().unwrap_or(0)).filter_map(|i| storage.key(i).ok().flatten());
    all.filter(|k| k.starts_with(PLACE)).collect()
}

pub struct Goes {
    own: Rc<str>,
    /// Something is in it.
    is_used: Rc<Cell<bool>>,
    /// Those of others that were read: they are emptied when their drives are written.
    others: Vec<String>,
    listener: Option<Closure<dyn FnMut()>>,
}

impl Goes {
    pub fn new(studio: Studio) -> Self {
        let number = (web_sys::js_sys::Math::random() * 1e15) as u64;
        let own: Rc<str> = format!("{PLACE}{number}").into();
        let mut goes = Self {
            own: Rc::clone(&own),
            is_used: Rc::default(),
            others: Vec::new(),
            listener: None,
        };
        let Some(window) = web_sys::window() else {
            return goes;
        };
        let Some(document) = window.document() else {
            return goes;
        };
        let page = document.clone();
        let is_used = Rc::clone(&goes.is_used);
        let listener = Closure::<dyn FnMut()>::new(move || {
            // The same for a tab that is shown again: then there is nothing to do.
            if !page.hidden() {
                return;
            }
            let Some(all) = studio.before_it_goes() else {
                return;
            };
            if let (Some(text), Some(storage)) = (left::to_text(&all), storage()) {
                is_used.set(true);
                if storage.set_item(&own, &text).is_err() {
                    log::warn!("the browser does not keep what is not stored yet");
                }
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

    /// Everything is written.
    pub fn nothing_is_left(&mut self) {
        // Asked in every frame.
        if !self.is_used.replace(false) && self.others.is_empty() {
            return;
        }
        let Some(storage) = storage() else { return };
        for place in self.others.drain(..) {
            let _ = storage.remove_item(&place);
        }
        let _ = storage.remove_item(&self.own);
    }

    /// What other windows have not written. One of them may still be open: the same drive is only stored once.
    pub fn left_by_others(&mut self) -> Vec<(TrackSource, Vec<u8>)> {
        let Some(storage) = storage() else {
            return Vec::new();
        };
        self.others = places(&storage);
        self.others.retain(|p| **p != *self.own);
        let texts = self.others.iter().filter_map(|p| storage.get_item(p).ok()?);
        texts.flat_map(|t| left::from_text(&t)).collect()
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
