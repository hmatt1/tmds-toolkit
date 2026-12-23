//! For `tests/browser/walk.js`: what is painted and where, so that a script in a real browser can click on it like a visitor. Only with the
//! feature `browser-tests`, which the published site never has.

use std::cell::RefCell;

use eframe::egui::{self, FullOutput, Shape};
use wasm_bindgen::prelude::*;

thread_local! {
    /// The texts of the last frame, each with the middle of its place.
    static SEEN: RefCell<Vec<(String, [f32; 2])>> = const { RefCell::new(Vec::new()) };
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

/// `window.tmdsSeen()`: `[[text, [x, y]], ...]`
pub fn open(ctx: &egui::Context) {
    ctx.add_plugin(Eyes);
    let seen = Closure::<dyn Fn() -> String>::new(|| {
        SEEN.with(|s| serde_json::to_string(&*s.borrow()).unwrap_or_default())
    });
    if let Some(window) = web_sys::window() {
        let _ = web_sys::js_sys::Reflect::set(&window, &"tmdsSeen".into(), seen.as_ref());
    }
    seen.forget();
}
