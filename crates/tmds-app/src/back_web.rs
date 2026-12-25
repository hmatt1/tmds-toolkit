//! The phone's *back* (`docs/studio/touch.md`): a page cannot switch it off, but it can have an entry of its own in the browser's history. Then "back" takes
//! that away and leaves the page alone, and the app closes what is open.
//!
//! The entry is there only while something is open, so nobody is held back who wants to leave. It is added only after a touch: browsers jump over entries
//! that a page has added by itself, and over the page with them. A page that was opened from another one, as the recycle bin from the library, has an entry
//! more: whoever goes "back" twice quickly is where they began, and not away.

use std::cell::Cell;

use eframe::egui;
use wasm_bindgen::prelude::*;
use web_sys::{History, PopStateEvent};

/// What our entries hold, by which they are known, before how many of them there are.
const OURS: &str = "tmds: something is open ";

#[derive(Clone, Copy, Default)]
struct Now {
    /// So many of our entries are there up to the one that is shown.
    there: usize,
    /// We go back ourselves, since nothing is open any more. The browser tells of that later.
    leaves: bool,
    /// Somebody has touched the page since the last entry was used up.
    is_touched: bool,
    pressed: usize,
    /// Here nobody can go back, and an entry would only make it possible: see [`listen`].
    is_off: bool,
}

thread_local! {
    static NOW: Cell<Now> = const { Cell::new(Now { there: 0, leaves: false, is_touched: false, pressed: 0, is_off: false }) };
}

fn change(f: impl FnOnce(&mut Now)) {
    let mut now = NOW.get();
    f(&mut now);
    NOW.set(now);
}

fn history() -> Option<History> {
    web_sys::window()?.history().ok()
}

fn ours(state: &JsValue) -> usize {
    let text = state.as_string().unwrap_or_default();
    let count = text.strip_prefix(OURS).and_then(|n| n.parse().ok());
    count.unwrap_or(0)
}

/// To be called once.
pub fn listen(ctx: &egui::Context) {
    let (Some(window), Some(history)) = (web_sys::window(), history()) else {
        return;
    };
    // An iPhone has no "back" but a swipe from the edge, where the thumb steers, and only if there is something to go back to.
    let vendor = web_sys::js_sys::Reflect::get(&window.navigator(), &"vendor".into());
    let vendor = vendor.ok().and_then(|v| v.as_string());
    let is_apples = vendor.is_some_and(|v| v.starts_with("Apple"));
    let is_alone = history.length().is_ok_and(|n| n <= 1);
    change(|n| {
        n.is_off = is_apples && is_alone;
        // The page was loaded again while something was open.
        n.there = history.state().map_or(0, |s| ours(&s));
    });
    let ctx = ctx.clone();
    let went = Closure::<dyn Fn(PopStateEvent)>::new(move |e: PopStateEvent| {
        change(|n| {
            let before = std::mem::replace(&mut n.there, ours(&e.state()));
            let by_us = std::mem::take(&mut n.leaves);
            if n.there < before && !by_us {
                n.pressed += before - n.there;
                n.is_touched = false;
            }
        });
        ctx.request_repaint();
    });
    let _ = window.add_event_listener_with_callback("popstate", went.as_ref().unchecked_ref());
    went.forget();
    let touched = Closure::<dyn Fn()>::new(|| change(|n| n.is_touched = true));
    for event in ["pointerup", "keydown"] {
        let f = touched.as_ref().unchecked_ref();
        let _ = window.add_event_listener_with_callback_and_bool(event, f, true);
    }
    touched.forget();
}

/// How often "back" was pressed since the last call.
pub fn was_pressed() -> usize {
    let mut pressed = 0;
    change(|n| pressed = std::mem::take(&mut n.pressed));
    pressed
}

/// In every turn: how many things there are that "back" would close one after the other.
pub fn is_open(open: usize) {
    let now = NOW.get();
    if now.leaves || now.is_off {
        return;
    }
    let Some(history) = history() else { return };
    if open > now.there && now.is_touched {
        // One for each touch. A browser that takes no more of them does without.
        let next = now.there + 1;
        let added = history.push_state(&format!("{OURS}{next}").into(), "");
        change(|n| {
            n.is_touched = false;
            n.there += usize::from(added.is_ok());
        });
    } else if open < now.there {
        let back = i32::try_from(now.there - open).unwrap_or(1);
        if history.go_with_delta(-back).is_ok() {
            change(|n| (n.there, n.leaves) = (open, true));
        }
    }
}
