//! Fingers on the page, from the browser itself. eframe tells of them, too, but a picture later than of a key: it runs the app at `pointerdown`, before
//! `touchstart` has told which finger that was, and the next picture only shows what came of that. This hears `pointerdown` first.
//!
//! Not every browser tells of each end. So the list of the fingers that are really there, which comes with each touch event, is compared with those that are
//! known; and a page that was hidden has none.

/// Which finger of the pointer events is which of the touch events: they are numbered apart. A finger comes down in both, first here, then there.
#[derive(Default)]
struct Pairs(Vec<(i32, Option<i32>)>);

impl Pairs {
    fn pointer_down(&mut self, pointer: i32) {
        self.pointer_gone(pointer);
        self.0.push((pointer, None));
    }

    fn pointer_gone(&mut self, pointer: i32) {
        self.0.retain(|(p, _)| *p != pointer);
    }

    /// These have just come down in a touch event.
    fn touches_down(&mut self, new: impl IntoIterator<Item = i32>) {
        let mut open = self.0.iter_mut().filter(|(_, touch)| touch.is_none());
        for touch in new {
            if let Some(pair) = open.next() {
                pair.1 = Some(touch);
            }
        }
    }

    /// Only these are there. The pointers of all others, which are forgotten here.
    fn missing(&mut self, there: &[i32]) -> Vec<i32> {
        let is_gone = |(_, touch): &(i32, Option<i32>)| touch.is_some_and(|t| !there.contains(&t));
        let gone = self.0.iter().filter(|p| is_gone(p)).map(|p| p.0).collect();
        self.0.retain(|p| !is_gone(p));
        gone
    }
}

#[cfg(target_arch = "wasm32")]
pub use web::{listen, take, was_hidden};

#[cfg(target_arch = "wasm32")]
mod web {
    use std::cell::{Cell, RefCell};

    use eframe::egui::{self, TouchPhase};
    use wasm_bindgen::prelude::*;
    use web_sys::{Document, HtmlCanvasElement, PointerEvent, TouchEvent, TouchList};

    use super::Pairs;
    use crate::keys::Touch;

    thread_local! {
        static CAME: RefCell<Vec<Touch>> = const { RefCell::new(Vec::new()) };
        static PAIRS: RefCell<Pairs> = RefCell::default();
        static WAS_HIDDEN: Cell<bool> = const { Cell::new(false) };
    }

    /// To be called once.
    pub fn listen(ctx: &egui::Context) {
        let Some(document) = web_sys::window().and_then(|w| w.document()) else {
            return;
        };
        let its = ctx.clone();
        let pointers = ["pointerdown", "pointermove", "pointerup", "pointercancel"];
        hear(&document, &pointers, move |e: PointerEvent| {
            pointer(&its, &e)
        });
        let its = ctx.clone();
        let touches = ["touchstart", "touchmove", "touchend", "touchcancel"];
        hear(&document, &touches, move |e: TouchEvent| touch(&its, &e));
        let page = document.clone();
        hear(
            &document,
            &["visibilitychange"],
            move |_: web_sys::Event| {
                if page.hidden() {
                    // Nobody runs the app before it is seen again, and by then all looks as if nothing had been.
                    WAS_HIDDEN.set(true);
                    CAME.take();
                    PAIRS.take();
                }
            },
        );
    }

    /// On the way down, so before eframe.
    fn hear<E: wasm_bindgen::convert::FromWasmAbi + 'static>(
        document: &Document,
        events: &[&str],
        f: impl Fn(E) + 'static,
    ) {
        let f = Closure::<dyn Fn(E)>::new(f);
        for event in events {
            let f = f.as_ref().unchecked_ref();
            let _ = document.add_event_listener_with_callback_and_bool(event, f, true);
        }
        f.forget();
    }

    fn came(ctx: &egui::Context, pointer: i32, phase: TouchPhase, pos: egui::Pos2) {
        let finger = (egui::TouchDeviceId(0), egui::TouchId::from(pointer));
        CAME.with_borrow_mut(|all| all.push(Touch { finger, phase, pos }));
        ctx.request_repaint();
    }

    fn pointer(ctx: &egui::Context, e: &PointerEvent) {
        // Not those on a dialog that lies over the app.
        let on_canvas = e
            .target()
            .is_some_and(|t| t.has_type::<HtmlCanvasElement>());
        if e.pointer_type() != "touch" || !on_canvas {
            return;
        }
        let pointer = e.pointer_id();
        let phase = match e.type_().as_str() {
            "pointerdown" => TouchPhase::Start,
            "pointermove" => TouchPhase::Move,
            "pointerup" => TouchPhase::End,
            _ => TouchPhase::Cancel,
        };
        PAIRS.with_borrow_mut(|p| match phase {
            TouchPhase::Start => p.pointer_down(pointer),
            TouchPhase::Move => {}
            TouchPhase::End | TouchPhase::Cancel => p.pointer_gone(pointer),
        });
        let pos = egui::pos2(e.client_x() as f32, e.client_y() as f32) / ctx.zoom_factor();
        came(ctx, pointer, phase, pos);
    }

    fn numbers(all: &TouchList) -> Vec<i32> {
        let all = (0..all.length()).filter_map(|i| all.get(i));
        all.map(|t| t.identifier()).collect()
    }

    fn touch(ctx: &egui::Context, e: &TouchEvent) {
        let missing = PAIRS.with_borrow_mut(|p| {
            if e.type_() == "touchstart" {
                p.touches_down(numbers(&e.changed_touches()));
            }
            p.missing(&numbers(&e.touches()))
        });
        for pointer in missing {
            came(ctx, pointer, TouchPhase::Cancel, egui::Pos2::ZERO);
        }
    }

    /// What has come since the last call.
    pub fn take() -> Vec<Touch> {
        CAME.take()
    }

    /// Whether the page was hidden since the last call.
    pub fn was_hidden() -> bool {
        WAS_HIDDEN.replace(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_finger_that_is_not_there_any_more_is_found() {
        let mut p = Pairs::default();
        // Two at once, as with both thumbs. The numbers have nothing to do with each other.
        p.pointer_down(12);
        p.pointer_down(13);
        // The second event may come before the first one is told of as a touch.
        assert!(p.missing(&[]).is_empty());
        p.touches_down([0, 1]);
        assert!(p.missing(&[1, 0]).is_empty());
        // The end of 12 is told, that of 13 is not: the next finger brings it out, and gets the number that is free again.
        p.pointer_gone(12);
        assert!(p.missing(&[1]).is_empty());
        p.pointer_down(14);
        p.touches_down([0]);
        assert_eq!(p.missing(&[0]), [13]);
        assert!(p.missing(&[0]).is_empty(), "once");
        // One that is held stays, whatever else comes and goes.
        for pointer in 20..40 {
            p.pointer_down(pointer);
            p.touches_down([1]);
            assert!(p.missing(&[0, 1]).is_empty());
            p.pointer_gone(pointer);
            assert!(p.missing(&[0]).is_empty());
        }
        assert_eq!(p.missing(&[]), [14]);
    }
}
