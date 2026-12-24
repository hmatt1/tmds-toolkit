//! Fingers on the page, from the browser itself. eframe tells of them, too, but a picture later than of a key: it runs the app at `pointerdown`, before
//! `touchstart` has told which finger that was, and the next picture only shows what came of that. This hears `pointerdown` first. It also learns whether
//! a finger is the only one, so that one whose end no browser has told is not held for ever.

use std::cell::RefCell;

use eframe::egui::{self, TouchPhase};
use wasm_bindgen::prelude::*;

use crate::keys::Touch;

thread_local! {
    static CAME: RefCell<Vec<Touch>> = const { RefCell::new(Vec::new()) };
}

/// To be called once.
pub fn listen(ctx: &egui::Context) {
    let Some(document) = web_sys::window().and_then(|w| w.document()) else {
        return;
    };
    let ctx = ctx.clone();
    let hears = Closure::<dyn Fn(web_sys::PointerEvent)>::new(move |e: web_sys::PointerEvent| {
        // Not those on a dialog that lies over the app.
        let on_canvas = e
            .target()
            .is_some_and(|t| t.has_type::<web_sys::HtmlCanvasElement>());
        if e.pointer_type() != "touch" || !on_canvas {
            return;
        }
        let phase = match e.type_().as_str() {
            "pointerdown" => TouchPhase::Start,
            "pointermove" => TouchPhase::Move,
            "pointerup" => TouchPhase::End,
            _ => TouchPhase::Cancel,
        };
        let zoom = ctx.zoom_factor();
        let touch = Touch {
            finger: (egui::TouchDeviceId(0), egui::TouchId::from(e.pointer_id())),
            phase,
            pos: egui::pos2(e.client_x() as f32, e.client_y() as f32) / zoom,
            is_only_one: phase == TouchPhase::Start && e.is_primary(),
        };
        CAME.with_borrow_mut(|all| all.push(touch));
        ctx.request_repaint();
    });
    for event in ["pointerdown", "pointermove", "pointerup", "pointercancel"] {
        let f = hears.as_ref().unchecked_ref();
        // On the way down, so before eframe.
        let _ = document.add_event_listener_with_callback_and_bool(event, f, true);
    }
    hears.forget();
}

/// What has come since the last call.
pub fn take() -> Vec<Touch> {
    CAME.take()
}
