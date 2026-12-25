//! A tab that is hidden or closed: a finished drive at the wheel is handed over as it is, and what is not in the library yet is put where a browser keeps it
//! at once (`library/left.rs`). No frame comes any more then, and the database answers too late.
//!
//! How often somebody has tried goes on its way into the library in that moment, too. If the browser stops it, that is no drive.
//!
//! Each window has its own place, so that two do not write over each other. If this one comes back, it goes on storing, and empties its place when
//! everything is written. If not, the next visit finds it.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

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

/// Something to be sent once.
type Send = Box<dyn FnOnce()>;

pub struct Goes {
    own: Rc<str>,
    /// The tries that nobody has written yet, and whether the page has sent them.
    tries: Rc<RefCell<Option<Send>>>,
    has_sent: Rc<Cell<bool>>,
    /// Something is in it.
    is_used: Rc<Cell<bool>>,
    /// Those of others that were read, with what was in them: they are emptied when their drives are written.
    others: Vec<(String, String)>,
    listener: Option<Closure<dyn FnMut(web_sys::Event)>>,
}

impl Goes {
    pub fn new(studio: Studio) -> Self {
        let number = (web_sys::js_sys::Math::random() * 1e15) as u64;
        let own: Rc<str> = format!("{PLACE}{number}").into();
        let mut goes = Self {
            own: Rc::clone(&own),
            tries: Rc::default(),
            has_sent: Rc::default(),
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
        let (tries, has_sent) = (Rc::clone(&goes.tries), Rc::clone(&goes.has_sent));
        let listener = Closure::<dyn FnMut(web_sys::Event)>::new(move |e: web_sys::Event| {
            // The same for a tab that is shown again: then there is nothing to do. One that goes need not have been hidden before.
            if e.type_() == "visibilitychange" && !page.hidden() {
                return;
            }
            let send = tries.try_borrow_mut().ok().and_then(|mut t| t.take());
            if let Some(send) = send {
                has_sent.set(true);
                send();
            }
            let Some(all) = studio.before_it_goes() else {
                return;
            };
            let Some(storage) = storage().filter(|_| !all.is_empty()) else {
                return;
            };
            is_used.set(true);
            let mut texts = left::ROOMS.iter().filter_map(|r| left::to_text(&all, *r));
            if !texts.any(|t| storage.set_item(&own, &t).is_ok()) {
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

    /// What is to be sent when the page is hidden: the tries that are not written yet.
    pub fn send_tries(&self, send: Option<Send>) {
        *self.tries.borrow_mut() = send;
    }

    /// Whether they have been sent since the last time that somebody asked.
    pub fn has_sent_tries(&self) -> bool {
        self.has_sent.take()
    }

    /// Everything is written. Whether another tab has left more since: then its place is as it was, and has to be read again.
    pub fn nothing_is_left(&mut self) -> bool {
        // Asked in every frame.
        if !self.is_used.replace(false) && self.others.is_empty() {
            return false;
        }
        let Some(storage) = storage() else {
            return false;
        };
        let mut is_more = false;
        for (place, was) in self.others.drain(..) {
            let now = storage.get_item(&place).ok().flatten();
            if now.as_ref().is_none_or(|now| *now == was) {
                let _ = storage.remove_item(&place);
            } else {
                is_more = true;
            }
        }
        let _ = storage.remove_item(&self.own);
        is_more
    }

    /// What other windows have not written, and how many more they had no room for. One of them may still be open: the same drive is only stored once. What a
    /// newer version has left stays where it is.
    pub fn left_by_others(&mut self) -> left::Left {
        let (mut all, mut missing) = (Vec::new(), 0);
        let Some(storage) = storage() else {
            return (all, missing);
        };
        for place in places(&storage) {
            if *place == *self.own {
                continue;
            }
            let Some(text) = storage.get_item(&place).ok().flatten() else {
                continue;
            };
            if let Some((drives, more)) = left::from_text(&text) {
                all.extend(drives);
                missing += more;
                self.others.push((place, text));
            }
        }
        (all, missing)
    }

    /// Everything is forgotten, whoever has put it there.
    pub fn forget(&mut self) {
        self.others.clear();
        self.send_tries(None);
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
