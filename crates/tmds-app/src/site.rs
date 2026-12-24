//! What the page around the app knows and the app says: that there is a newer version, and whether the page can be installed (`docs/studio/offline.md`).
//! `index.html` tells it. On the desktop nobody does, so there is nothing to say.

use eframe::egui;

/// Whether the page can get an icon of its own.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(not(any(test, target_arch = "wasm32")), allow(dead_code))]
pub enum Install {
    /// It has one, or the browser does not say that it can.
    #[default]
    No,
    /// The browser asks when it is told to.
    Offered,
    /// An iPhone or iPad: only the person can do it.
    ByHand,
    /// This is the one on an iPhone's Home Screen. Its library is not the one in Safari.
    OwnLibrary,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Site {
    /// The next page that is loaded is a newer version.
    pub is_new: bool,
    pub install: Install,
}

fn id() -> egui::Id {
    egui::Id::unique("site")
}

pub fn now(ctx: &egui::Context) -> Site {
    ctx.data(|d| d.get_temp(id())).unwrap_or_default()
}

#[cfg_attr(not(any(test, target_arch = "wasm32")), allow(dead_code))]
pub fn tell(ctx: &egui::Context, site: Site) {
    ctx.data_mut(|d| d.insert_temp(id(), site));
    ctx.request_repaint();
}

/// The browser's own question.
pub fn install() {
    #[cfg(target_arch = "wasm32")]
    web::install();
}

#[cfg(target_arch = "wasm32")]
pub use web::listen;

#[cfg(target_arch = "wasm32")]
mod web {
    use std::cell::RefCell;

    use eframe::egui;
    use wasm_bindgen::prelude::wasm_bindgen;

    use super::{Install, Site, tell};

    #[wasm_bindgen]
    extern "C" {
        /// In `index.html`.
        #[wasm_bindgen(js_name = tmdsInstall)]
        pub fn install();
    }

    thread_local! {
        static CTX: RefCell<Option<egui::Context>> = const { RefCell::new(None) };
    }

    /// To be called once, when the app begins.
    pub fn listen(ctx: &egui::Context) {
        CTX.set(Some(ctx.clone()));
    }

    /// For `index.html`, whenever something of it is new, and once when the app has started.
    #[wasm_bindgen]
    pub fn site(is_new: bool, install: &str) {
        let install = match install {
            "offered" => Install::Offered,
            "by hand" => Install::ByHand,
            "own library" => Install::OwnLibrary,
            _ => Install::No,
        };
        CTX.with_borrow(|ctx| {
            if let Some(ctx) = ctx {
                tell(ctx, Site { is_new, install });
            }
        });
    }
}
