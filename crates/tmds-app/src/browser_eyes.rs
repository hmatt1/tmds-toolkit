//! For `tests/browser/walk.js`: what is painted and where, so that a script in a real browser can click on it like a visitor. Only with the
//! feature `browser-tests`, which the published site never has.

use std::cell::{Cell, RefCell};

use eframe::egui::{self, FullOutput, Shape};
use wasm_bindgen::prelude::*;

thread_local! {
    /// The texts of the last frame, each with the middle of its place.
    static SEEN: RefCell<Vec<(String, [f32; 2])>> = const { RefCell::new(Vec::new()) };
    /// Whoever is at the wheel is to be at the finish with the next turn: which drive it is, and whether the race goes on behind the line.
    static FINISH: Cell<Option<(usize, bool)>> = const { Cell::new(None) };
}

/// Before each turn of the session.
pub fn drive(session: &mut tmds_session::Session) {
    let Some((n, goes_on)) = FINISH.take() else {
        return;
    };
    let is_there = crate::test_drive::to_the_line(session, n, 0);
    if is_there && !goes_on {
        let params = serde_json::json!({});
        let _ = session.call(tmds_session::Caller::Person, "drive.pause", params);
    }
}

struct Eyes;

fn look(shape: &Shape, clip: egui::Rect, seen: &mut Vec<(String, [f32; 2])>) {
    match shape {
        Shape::Vec(all) => all.iter().for_each(|s| look(s, clip, seen)),
        Shape::Text(t) => {
            let at = t.visual_bounding_rect().intersect(clip);
            if at.is_positive() {
                let at = at.center();
                seen.push((t.galley.text().trim().to_owned(), [at.x, at.y]));
            }
        }
        _ => {}
    }
}

impl egui::Plugin for Eyes {
    fn debug_name(&self) -> &'static str {
        "eyes"
    }

    fn output_hook(&mut self, _ctx: &egui::Context, output: &mut FullOutput) {
        SEEN.with(|seen| {
            let seen = &mut *seen.borrow_mut();
            seen.clear();
            for s in &output.shapes {
                look(&s.shape, s.clip_rect, seen);
            }
        });
    }
}

/// `window.tmdsSeen()`: `[[text, [x, y]], ...]`. `window.tmdsFinish(n, goes_on)`: a whole race on Stadium A1 ([`crate::test_drive`]), which nobody can drive with
/// keys from a script.
pub fn open(ctx: &egui::Context) {
    ctx.add_plugin(Eyes);
    let seen = Closure::<dyn Fn() -> String>::new(|| {
        SEEN.with(|s| serde_json::to_string(&*s.borrow()).unwrap_or_default())
    });
    if let Some(window) = web_sys::window() {
        let _ = web_sys::js_sys::Reflect::set(&window, &"tmdsSeen".into(), seen.as_ref());
    }
    let finish = Closure::<dyn Fn(u32, bool)>::new(|n: u32, goes_on| {
        FINISH.set(Some((n as usize, goes_on)));
    });
    if let Some(window) = web_sys::window() {
        let _ = web_sys::js_sys::Reflect::set(&window, &"tmdsFinish".into(), finish.as_ref());
    }
    seen.forget();
    finish.forget();
}
