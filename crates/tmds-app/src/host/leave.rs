//! The browser's own question before a page is left, for as long as something would be lost: drives that are kept nowhere, and
//! what is just being written into the library, and a drive that somebody is in the middle of. What it says is the
//! browser's; it shows it only to somebody who has clicked or pressed something on the page.

use std::cell::Cell;
use std::rc::Rc;

use wasm_bindgen::JsCast as _;
use wasm_bindgen::closure::Closure;

#[derive(Default)]
pub struct Leave {
    asks: Rc<Cell<bool>>,
    /// Put there with the first need: a page that asks nothing has nobody listening.
    listener: Option<Closure<dyn FnMut(web_sys::BeforeUnloadEvent)>>,
}

impl Leave {
    pub fn asks(&mut self, yes: bool) {
        self.asks.set(yes);
        if !yes || self.listener.is_some() {
            return;
        }
        let asks = Rc::clone(&self.asks);
        let ask = move |e: web_sys::BeforeUnloadEvent| {
            if asks.get() {
                e.prevent_default();
                // Older browsers go by this.
                e.set_return_value("Something of yours is not stored yet.");
            }
        };
        let listener = Closure::<dyn FnMut(_)>::new(ask);
        if let Some(window) = web_sys::window() {
            let f = listener.as_ref().unchecked_ref();
            if window
                .add_event_listener_with_callback("beforeunload", f)
                .is_err()
            {
                log::warn!("the browser does not take a question before the page is left");
            }
        }
        self.listener = Some(listener);
    }
}

impl Drop for Leave {
    fn drop(&mut self) {
        if let (Some(window), Some(l)) = (web_sys::window(), &self.listener) {
            let f = l.as_ref().unchecked_ref();
            let _ = window.remove_event_listener_with_callback("beforeunload", f);
        }
    }
}
