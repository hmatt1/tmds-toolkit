//! TrackMania DS toolkit viewer. Native: `cargo run -p tmds-app [rom [save]] [--view V] [--select NAME] [--ghosts MEDALS] [--time SECONDS]
//! [--film FILE [--film-with JSON]] [--open PATH] [--tab N]`.
//! Web: `trunk serve` in this crate's directory. See `docs/app.md`.
#![cfg_attr(feature = "no-console", windows_subsystem = "windows")]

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
mod site;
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

    // Before anything else: no window, no library, no graphics card.
    match std::env::args_os()
        .nth(1)
        .and_then(|a| a.into_string().ok())
    {
        Some(a) if a == "--version" => {
            println!("tmds-app {}", tmds_core::version());
            return Ok(());
        }
        Some(a) if a == "--help" => {
            println!("{}", app::Startup::USAGE);
            return Ok(());
        }
        _ => {}
    }
    // Nobody sits in front of a film by command, so no window may wait for an answer.
    let is_seen = !std::env::args_os().any(|a| a == "--film");
    if is_seen {
        no_console::says_why_it_stops();
    }

    // Optional file to open at start (handy for testing large files), then what to show once it has loaded.
    let (initial, startup) = match app::Startup::from_args(std::env::args_os().skip(1)) {
        Ok(parsed) => parsed,
        Err(msg) => {
            eprintln!("tmds-app: {msg}\n{}", app::Startup::USAGE);
            if is_seen {
                no_console::tell(&format!(
                    "It was started with something it doesn't know: {msg}."
                ));
            }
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
                .with_icon(icon())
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
    if let Err(e) = &ended
        && is_seen
    {
        no_console::tell(&format!(
            "It could not open its window. It needs a graphics card with Vulkan, DirectX 12 or OpenGL, and a driver for it that is not too old.\n\n{e}"
        ));
    }
    ended
}

/// Of the window, and in the bar with all windows.
#[cfg(not(target_arch = "wasm32"))]
fn icon() -> eframe::egui::IconData {
    let png = include_bytes!("../web/icon-192.png");
    eframe::icon_data::from_png_bytes(png).unwrap_or_default()
}

/// Without a console there is nobody to read what is said there: then a small window says why there is no large one.
#[cfg(all(feature = "no-console", windows))]
mod no_console {
    /// Waits until somebody has closed it.
    pub fn tell(why: &str) {
        let text = format!("{why}\n\nVersion {}", tmds_core::version());
        // On a thread of its own: the app's may be in the middle of something of Windows'.
        let shown = std::thread::spawn(move || {
            rfd::MessageDialog::new()
                .set_level(rfd::MessageLevel::Error)
                .set_title("TrackMania DS toolkit")
                .set_description(text)
                .show();
        });
        let _ = shown.join();
    }

    /// If the app itself stops because of a mistake in it. Jobs on other threads are caught and told in the window.
    pub fn says_why_it_stops() {
        let before = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            before(info);
            if std::thread::current().name() == Some("main") {
                tell(&format!(
                    "The toolkit has stopped because of a mistake in it. What you have kept is still there.\n\n{info}"
                ));
            }
        }));
    }
}

#[cfg(not(any(target_arch = "wasm32", all(feature = "no-console", windows))))]
mod no_console {
    pub fn tell(_: &str) {}
    pub fn says_why_it_stops() {}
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

    /// In a worker, which has this same program (`host/team.rs`): the tries of this training are to be driven, in this world. Whether they can be.
    #[wasm_bindgen]
    pub fn tries_open(pack: &[u8], world: &[u8]) -> bool {
        crate::host::team::open(pack, world)
    }

    /// In a worker: drives these.
    #[wasm_bindgen]
    pub fn tries_drive(tries: &[u32]) -> Vec<u8> {
        crate::host::team::drive(tries)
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
                    crate::site::listen(&cc.egui_ctx);
                    #[cfg(feature = "browser-tests")]
                    crate::browser_eyes::open(&cc.egui_ctx);
                    let library = crate::library::Library::of_this_user();
                    Ok(Box::new(crate::app::TmdsApp::new(cc, library)))
                }),
            )
            .await
    }
}
