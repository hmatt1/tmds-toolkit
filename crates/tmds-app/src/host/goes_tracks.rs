//! A tab that is hidden or closed: tracks that are built here and are not in the library as they are now are put where a browser keeps them at once.
//! No frame comes any more then, and the database answers too late. The same for blocks that are changed here. Finished drives have the same for themselves.
//!
//! What is put where, and when it goes, is in `library/left_tracks.rs`. Here is only the browser.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::rc::Rc;

use tmds_session::Studio;
use tmds_session::own_blocks::LeftBlock;
use wasm_bindgen::JsCast as _;
use wasm_bindgen::closure::Closure;

use crate::library::index::Meant;
use crate::library::left_tracks::{LeftTrack, Places, Shelf};

type Bases = BTreeMap<u32, Option<Meant>>;

fn storage() -> Option<web_sys::Storage> {
    web_sys::window()?.local_storage().ok()?
}

impl Shelf for web_sys::Storage {
    fn names(&self) -> Vec<String> {
        let all = (0..self.length().unwrap_or(0)).filter_map(|i| self.key(i).ok().flatten());
        all.collect()
    }

    fn get(&self, name: &str) -> Option<String> {
        self.get_item(name).ok().flatten()
    }

    fn set(&mut self, name: &str, text: &str) -> bool {
        self.set_item(name, text).is_ok()
    }

    fn remove(&mut self, name: &str) {
        let _ = self.remove_item(name);
    }
}

pub struct Goes {
    places: Rc<RefCell<Places<LeftTrack>>>,
    block_places: Rc<RefCell<Places<LeftBlock>>>,
    /// Blocks of a game that is closed, on their way into the library.
    blocks_aside: Rc<RefCell<Vec<LeftBlock>>>,
    /// What the library has of each track.
    bases: Rc<RefCell<Bases>>,
    /// The person wants this browser to keep their files.
    may_keep: Rc<Cell<bool>>,
    listener: Option<Closure<dyn FnMut(web_sys::Event)>>,
}

impl Goes {
    pub fn new(studio: Studio) -> Self {
        let number = (web_sys::js_sys::Math::random() * 1e15) as u64;
        let mut goes = Self {
            places: Rc::new(RefCell::new(Places::new(number))),
            block_places: Rc::new(RefCell::new(Places::new(number))),
            blocks_aside: Rc::default(),
            bases: Rc::default(),
            may_keep: Rc::default(),
            listener: None,
        };
        let Some(window) = web_sys::window() else {
            return goes;
        };
        let Some(document) = window.document() else {
            return goes;
        };
        let page = document.clone();
        let (places, bases) = (Rc::clone(&goes.places), Rc::clone(&goes.bases));
        let may_keep = Rc::clone(&goes.may_keep);
        let block_places = Rc::clone(&goes.block_places);
        let blocks_aside = Rc::clone(&goes.blocks_aside);
        let listener = Closure::<dyn FnMut(web_sys::Event)>::new(move |e: web_sys::Event| {
            // The same for a tab that is shown again: then there is nothing to do. One that goes need not have been hidden before.
            if e.type_() == "visibilitychange" && !page.hidden() {
                return;
            }
            // With the box unticked nothing of theirs is kept, this neither. The page has asked whether it may be left.
            if !may_keep.get() {
                return;
            }
            let (Ok(bases), Ok(mut places)) = (bases.try_borrow(), places.try_borrow_mut()) else {
                return;
            };
            let files = studio.tracks_not_stored();
            let one = |(n, bytes): (u32, Vec<u8>)| LeftTrack {
                base: bases.get(&n).cloned().flatten(),
                bytes,
            };
            let all: Vec<LeftTrack> = files.into_iter().map(one).collect();
            let Some(mut storage) = storage() else {
                return;
            };
            let mut blocks = studio.blocks_to_put_aside();
            if let Ok(aside) = blocks_aside.try_borrow() {
                blocks.extend(aside.iter().cloned());
            }
            let has_room = match block_places.try_borrow_mut() {
                Ok(mut places) => places.leave(&mut storage, &blocks),
                Err(_) => blocks.is_empty(),
            };
            if !places.leave(&mut storage, &all) || !has_room {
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

    pub fn tell(&mut self, bases: Bases, may_keep: bool) {
        self.bases.replace(bases);
        self.may_keep.set(may_keep);
    }

    pub fn nothing_is_left(&mut self) {
        if let Some(mut storage) = storage() {
            self.places.borrow_mut().nothing_is_left(&mut storage);
        }
    }

    pub fn left_by_others(&mut self) -> Vec<LeftTrack> {
        let storage = storage();
        storage.map_or_else(Vec::new, |s| self.places.borrow_mut().left_by_others(&s))
    }

    pub fn tell_blocks_aside(&mut self, all: Vec<LeftBlock>) {
        self.blocks_aside.replace(all);
    }

    pub fn no_block_is_left(&mut self) {
        if let Some(mut storage) = storage() {
            self.block_places.borrow_mut().nothing_is_left(&mut storage);
        }
    }

    pub fn blocks_left_by_others(&mut self) -> Vec<LeftBlock> {
        let storage = storage();
        storage.map_or_else(Vec::new, |s| {
            self.block_places.borrow_mut().left_by_others(&s)
        })
    }

    pub fn forget(&mut self) {
        self.blocks_aside.borrow_mut().clear();
        if let Some(mut storage) = storage() {
            self.places.borrow_mut().forget(&mut storage);
            self.block_places.borrow_mut().forget(&mut storage);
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
