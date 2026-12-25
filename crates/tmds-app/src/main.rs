//! TrackMania DS toolkit viewer. Native: `cargo run -p tmds-app [rom [save]] [--view V] [--select NAME] [--ghosts MEDALS] [--time SECONDS]
//! [--film FILE [--film-with JSON]] [--open PATH] [--tab N]`.
//! Web: `trunk serve` in this crate's directory. See `docs/app.md`.

// The views that have not moved to the session yet may use egui's own widgets and input (clippy.toml). A test keeps this list.
#[allow(clippy::disallowed_methods)]
mod app;
#[cfg(target_arch = "wasm32")]
mod back_web;
#[allow(clippy::disallowed_methods)]
mod blocks;
#[cfg(all(feature = "browser-tests", target_arch = "wasm32"))]
mod browser_eyes;
#[allow(clippy::disallowed_methods)]
mod cars;
mod data_source;
#[allow(clippy::disallowed_methods)]
mod files;
mod films;
#[allow(clippy::disallowed_methods)]
mod hex_view;
mod host;
mod intake;
mod keys;
#[allow(clippy::disallowed_methods)]
mod library;
mod loader;
#[allow(clippy::disallowed_methods)]
mod model_view;
mod phone;
#[allow(clippy::disallowed_methods)]
mod pictures;
mod rom_source;
#[allow(clippy::disallowed_methods)]
mod save;
#[allow(clippy::disallowed_methods)]
mod sounds;
mod stays;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod stays_tests;
#[cfg(any(
    all(test, not(target_arch = "wasm32")),
    all(feature = "browser-tests", target_arch = "wasm32")
))]
mod test_drive;
/// The one GPU device the ROM tests share (see there for why).
#[cfg(all(test, not(target_arch = "wasm32")))]
#[path = "../../tmds-render/tests/common/mod.rs"]
mod test_gpu;
/// Writes made-up saves and custom tracks. `tmds-core` itself cannot write them.
#[cfg(all(test, not(target_arch = "wasm32")))]
#[path = "../../tmds-core/tests/common/custom.rs"]
mod test_saves;
/// Runs the views' real UI and painting on the shared test device.
#[cfg(all(test, not(target_arch = "wasm32")))]
mod test_ui;
#[allow(clippy::disallowed_methods)]
mod texts;
mod touch;
#[cfg(any(target_arch = "wasm32", test))]
mod touch_web;
#[allow(clippy::disallowed_methods)]
mod tracks;
#[allow(clippy::disallowed_methods)]
mod viewers;
mod widgets;

#[cfg(not(target_arch = "wasm32"))]
fn main() -> eframe::Result {
    use std::cell::RefCell;
    use std::rc::Rc;

    use eframe::egui;

    // Optional file to open at start (handy for testing large files), then what to show once it has loaded.
    let (initial, startup) = match app::Startup::from_args(std::env::args_os().skip(1)) {
        Ok(parsed) => parsed,
        Err(msg) => {
            eprintln!("tmds-app: {msg}\n{}", app::Startup::USAGE);
            std::process::exit(2);
        }
    };

    // At once, beside the making of the window: the game may be there before it.
    let library = library::Library::of_this_user();

    let window = library::folder::window();
    let graphics = app::say_if_slow(app::SLOW_START);
    // Taken by the app when it begins. A start that does not get so far leaves them for the next try.
    let waiting = Rc::new(RefCell::new(Some((library, initial, startup, graphics))));
    let has_begun = || waiting.borrow().is_none();
    let ended = app::start_with(app::graphics_are_chosen(), has_begun, |with| {
        let options = eframe::NativeOptions {
            viewport: egui::ViewportBuilder::default()
                .with_title("TrackMania DS toolkit")
                .with_inner_size(window.0)
                .with_maximized(window.1)
                .with_drag_and_drop(true),
            renderer: eframe::Renderer::Wgpu,
            wgpu_options: app::wgpu_options(with),
            ..Default::default()
        };
        let waiting = Rc::clone(&waiting);
        eframe::run_native(
            "tmds-app",
            options,
            Box::new(move |cc| {
                let taken = waiting.borrow_mut().take();
                let (library, initial, startup, graphics) = taken.ok_or("the app begins once")?;
                drop(graphics);
                let app = app::TmdsApp::new(cc, library);
                let app = app.with_initial_file(&cc.egui_ctx, initial, startup);
                Ok(Box::new(app))
            }),
        )
    });
    // What was cancelled with the window is gone when the program is, unless a drive does not answer.
    tmds_video::beside::wait_for_all(std::time::Duration::from_secs(60));
    match app::film_exit_code() {
        0 => {}
        code => std::process::exit(code),
    }
    ended
}

/// Web: nothing happens on module load. `index.html` first checks that the browser has WebGPU,
/// and only then calls [`web::start_app`].
#[cfg(target_arch = "wasm32")]
fn main() {}

#[cfg(target_arch = "wasm32")]
mod web {
    use eframe::wasm_bindgen::{JsCast as _, JsValue};
    use eframe::web_sys;
    use wasm_bindgen::prelude::wasm_bindgen;

    #[wasm_bindgen]
    extern "C" {
        /// Defined in `index.html`: hides the canvas and shows the HTML home screen with the
        /// error in a details element.
        #[wasm_bindgen(js_name = tmdsShowFailure)]
        fn show_failure(message: &str);
        /// The same for a graphics card that is gone, with a way back.
        #[wasm_bindgen(js_name = tmdsGraphicsLost)]
        pub fn graphics_lost(message: &str);
    }

    /// Start the app on `<canvas id=canvas_id>`. Rejects if eframe/wgpu cannot start; the page
    /// then shows its HTML fallback screen.
    #[wasm_bindgen]
    pub async fn start_app(canvas_id: String) -> Result<(), JsValue> {
        eframe::WebLogger::init(log::LevelFilter::Info).ok();

        // Any later panic (eframe's own hook logs it, then calls this one) swaps the dead canvas
        // for the HTML screen.
        std::panic::set_hook(Box::new(|info| show_failure(&info.to_string())));

        let canvas = web_sys::window()
            .and_then(|w| w.document())
            .and_then(|d| d.get_element_by_id(&canvas_id))
            .and_then(|e| e.dyn_into::<web_sys::HtmlCanvasElement>().ok())
            .ok_or_else(|| JsValue::from_str(&format!("no <canvas id=\"{canvas_id}\">")))?;

        let web_options = eframe::WebOptions {
            renderer: eframe::Renderer::Wgpu,
            wgpu_options: crate::app::wgpu_options(),
            ..Default::default()
        };
        eframe::WebRunner::new()
            .start(
                canvas,
                web_options,
                Box::new(|cc| {
                    crate::touch_web::listen(&cc.egui_ctx);
                    crate::back_web::listen(&cc.egui_ctx);
                    // Of a laptop whose screen can be touched, too, the browser says "fine".
                    let coarse = web_sys::window().map(|w| w.match_media("(pointer: coarse)"));
                    if coarse.is_some_and(|c| c.ok().flatten().is_some_and(|c| c.matches())) {
                        crate::phone::has_no_mouse(&cc.egui_ctx);
                    }
                    #[cfg(feature = "browser-tests")]
                    crate::browser_eyes::open(&cc.egui_ctx);
                    let library = crate::library::Library::of_this_user();
                    Ok(Box::new(crate::app::TmdsApp::new(cc, library)))
                }),
            )
            .await
    }
}
