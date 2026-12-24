//! The phone's *back* (`docs/studio/touch.md`): a page cannot switch it off, but it can have an entry of its own in the browser's history. Then "back" takes
//! that away and leaves the page alone, and the app closes what is open.
//!
//! The entry is there only while something is open, so nobody is held back who wants to leave. It is added only after a touch: browsers jump over entries
//! that a page has added by itself, and over the page with them.

use std::cell::Cell;

use eframe::egui;
use wasm_bindgen::prelude::*;
use web_sys::{History, PopStateEvent};

/// What our entry holds, by which it is known.
const OURS: &str = "tmds: something is open";

#[derive(Clone, Copy, Default)]
struct Now {
    /// Our entry is the one that is shown.
    is_there: bool,
    /// We go back ourselves, since nothing is open any more. The browser tells of that later.
    leaves: bool,
    /// Somebody has touched the page since the last entry was used up.
    is_touched: bool,
    was_pressed: bool,
    /// Here nobody can go back, and an entry would only make it possible: see [`listen`].
    is_off: bool,
}

thread_local! {
    static NOW: Cell<Now> = const { Cell::new(Now { is_there: false, leaves: false, is_touched: false, was_pressed: false, is_off: false }) };
}

fn change(f: impl FnOnce(&mut Now)) {
    let mut now = NOW.get();
    f(&mut now);
    NOW.set(now);
}

fn history() -> Option<History> {
    web_sys::window()?.history().ok()
}

fn is_ours(state: &JsValue) -> bool {
    state.as_string().as_deref() == Some(OURS)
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
        n.is_there = history.state().is_ok_and(|s| is_ours(&s));
    });
    let ctx = ctx.clone();
    let went = Closure::<dyn Fn(PopStateEvent)>::new(move |e: PopStateEvent| {
        change(|n| {
            n.is_there = is_ours(&e.state());
            let by_us = std::mem::take(&mut n.leaves);
            if !n.is_there && !by_us {
                n.was_pressed = true;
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

/// Whether "back" was pressed since the last call.
pub fn was_pressed() -> bool {
    let mut pressed = false;
    change(|n| pressed = std::mem::take(&mut n.was_pressed));
    pressed
}

/// In every turn: whether there is something that "back" would close.
pub fn is_open(open: bool) {
    let now = NOW.get();
    if now.leaves || now.is_off {
        return;
    }
    let Some(history) = history() else { return };
    if open && !now.is_there && now.is_touched {
        // A browser that takes no more of them does without.
        let added = history.push_state(&OURS.into(), "").is_ok();
        change(|n| (n.is_there, n.is_touched) = (added, false));
    } else if !open && now.is_there && history.back().is_ok() {
        change(|n| (n.is_there, n.leaves) = (false, true));
    }
}
