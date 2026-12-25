//! The whole app on a desktop and on a phone, for looking at: `cargo test -p tmds-app --features review-renders -- --ignored write_app_review_renders`,
//! into `TMDS_RENDER_DIR`, which must be outside the repository. With an empty library of its own.

use std::time::{Duration, Instant};

use serde_json::json;
use tmds_session::Caller;

use super::*;
use crate::library::store::Memory;
use crate::test_gpu::{Gpu, gpu};
use crate::test_ui::{Patience, Window};
use crate::tracks::ghost_lines::renders::{folder, shoot};

const DESKTOP: [u32; 2] = [1280, 800];
const LAPTOP: [u32; 2] = [1000, 700];
const PHONE: [u32; 2] = [390, 844];
/// The same one on its side.
const LYING: [u32; 2] = [844, 390];
const SMALL_PHONE: [u32; 2] = [360, 640];
const TABLET: [u32; 2] = [820, 1180];
const SMALL_TABLET: [u32; 2] = [960, 520];
/// The lowest one, with all bars of the browser.
const LOWEST: [u32; 2] = [640, 300];

struct App<'g> {
    app: TmdsApp,
    w: Window,
    gpu: &'g Gpu,
    dir: std::path::PathBuf,
}

impl<'g> App<'g> {
    /// An app that has just begun.
    fn new(gpu: &'g Gpu, size: [u32; 2], dir: &std::path::Path) -> Self {
        let w = Window::new(Some(gpu), size);
        let mut cc = eframe::CreationContext::_new_kittest(w.ctx.clone());
        cc.wgpu_render_state.clone_from(&w.render_state);
        let mut a = App {
            app: TmdsApp::new(&cc, Library::new(Box::new(Memory::default()))),
            w,
            gpu,
            dir: dir.into(),
        };
        a.settle();
        a
    }

    fn add_the_game(&mut self) {
        let rom = std::env::var_os("TMDS_ROM").expect("TMDS_ROM");
        self.app.loader.load_path(&self.w.ctx, rom.into());
        let patience = Patience::new();
        while self.app.source_views.is_empty() || self.app.loader.is_busy() {
            self.frame();
            patience.check("the game");
        }
        self.settle();
    }

    fn with_the_game(gpu: &'g Gpu, size: [u32; 2], dir: &std::path::Path) -> Self {
        let mut a = Self::new(gpu, size, dir);
        a.add_the_game();
        a
    }

    fn frame(&mut self) -> Duration {
        self.app.host.turn_by(&self.w.ctx, 1.0 / 60.0);
        self.app.films.turn(&self.w.ctx, &self.app.host);
        let app = &mut self.app;
        self.w.frame(Vec::new(), |ui| {
            eframe::App::ui(app, ui, &mut eframe::Frame::_new_kittest());
        })
    }

    /// Until nothing moves, or for so long that it does not matter: these pictures are for looking at.
    fn settle(&mut self) {
        let (start, mut calm) = (Instant::now(), 0);
        while calm < 6 {
            let next = self.frame();
            let is_busy = self.app.host.shell().session().is_busy();
            let rests = next > Duration::from_millis(40) && !is_busy && self.app.is_settled();
            calm = if rests { calm + 1 } else { 0 };
            if start.elapsed() > Duration::from_secs(20) {
                println!("no rest: next in {next:?}, busy {is_busy}");
                return;
            }
        }
    }

    fn click(&mut self, text: &str) {
        let app = &mut self.app;
        self.w.click(text, |ui| {
            eframe::App::ui(app, ui, &mut eframe::Frame::_new_kittest());
        });
        self.settle();
    }

    /// Unfolds the card's **More**, and not the options beside the picture.
    fn more(&mut self) {
        let all = self.w.places.iter().rev();
        let at = all
            .filter(|(t, _)| t == "More")
            .map(|(_, r)| r.center())
            .next();
        let app = &mut self.app;
        self.w.click_at(at.expect("more"), |ui| {
            eframe::App::ui(app, ui, &mut eframe::Frame::_new_kittest());
        });
        self.settle();
    }

    /// If it is there: in a narrow window some buttons are elsewhere.
    fn click_if_there(&mut self, text: &str) {
        if self.w.find(text).is_some() {
            self.click(text);
        }
    }

    /// Opens and closes the card beside **Sound**.
    fn sound_card(&mut self) {
        let at = self.w.sound_arrow().expect("an arrow");
        let app = &mut self.app;
        self.w.click_at(at, |ui| {
            eframe::App::ui(app, ui, &mut eframe::Frame::_new_kittest());
        });
        self.settle();
    }

    fn call(&mut self, name: &str, params: serde_json::Value) {
        let mut session = self.app.host.shell().session();
        let done = session.call(Caller::Person, name, params);
        done.unwrap_or_else(|e| panic!("{name}: {e}"));
        drop(session);
    }

    fn save(&mut self, name: &str) {
        // Nothing is under the pointer, or it would be marked.
        let app = &mut self.app;
        let away = eframe::egui::Event::PointerMoved(eframe::egui::pos2(2.0, 2.0));
        self.w.frame(vec![away], |ui| {
            eframe::App::ui(app, ui, &mut eframe::Frame::_new_kittest());
        });
        let file = self.dir.join(format!("app_{name}_{}.png", self.w.size[0]));
        let app = &mut self.app;
        shoot(&self.w, self.gpu, &file, |ui| {
            eframe::App::ui(app, ui, &mut eframe::Frame::_new_kittest());
        });
        println!("{}", file.display());
    }

    /// Which of these texts can be seen, in reading order: to count the buttons.
    fn tell(&self, name: &str) {
        let all = self.w.places.iter().map(|(t, _)| t.replace('\n', " / "));
        println!(
            "{name} {}: {}",
            self.w.size[0],
            all.collect::<Vec<_>>().join(" | ")
        );
    }

    fn at_the_wheel(&mut self) {
        self.call("drive.start", json!({}));
        let patience = Patience::new();
        while self
            .app
            .host
            .shell()
            .session()
            .state()
            .drive
            .wheel()
            .is_none()
        {
            self.frame();
            patience.check("the wheel");
        }
    }
}

/// The card for a video, and the line at the bottom until it is saved.
#[test]
#[ignore = "needs TMDS_ROM and TMDS_RENDER_DIR"]
fn write_film_review_renders() {
    let dir = folder();
    let Some(shared) = gpu("write_film_review_renders") else {
        return;
    };
    for size in [DESKTOP, PHONE] {
        let mut a = App::with_the_game(&shared, size, &dir);
        a.click_if_there("OK");
        a.call("lines.set", json!({ "shown": true }));
        a.call("playback.play", json!({ "go_behind": true }));
        for _ in 0..400 {
            a.frame();
        }
        a.call("playback.pause", json!({}));
        a.settle();
        a.save("film_1_button");
        if size == PHONE {
            a.press("More");
        }
        a.click("Save as video");
        a.save("film_2_card");
        a.more();
        a.save("film_3_more");
        a.tell("film_3_more");
        a.more();
        a.click("1920 x 1080");
        a.click("(4K)");
        a.save("film_3_size");
        let film = dir.join("app_film.mp4");
        a.app.films.choose_next(Some(film.clone()));
        let app = &mut a.app;
        // Without waiting for it: it would be done.
        a.w.click("Save video", |ui| {
            eframe::App::ui(app, ui, &mut eframe::Frame::_new_kittest());
        });
        let patience = Patience::new();
        while !a.w.text.contains("seconds left") {
            a.frame();
            patience.check("some pictures");
        }
        a.save("film_4_saving");
        while a.app.films.is_busy() {
            a.frame();
            patience.check("the film");
        }
        a.settle();
        a.save("film_5_saved");
        a.tell("film_5_saved");
        std::fs::remove_file(&film).expect("the film");
    }
}

/// The way to a race on a phone, upright and on its side, and on a tablet: from the first page to the finish and what comes after it. What can be pressed
/// there and is smaller than a finger is written down.
#[test]
#[ignore = "needs TMDS_ROM and TMDS_RENDER_DIR"]
fn write_phone_review_renders() {
    let dir = folder();
    let Some(shared) = gpu("write_phone_review_renders") else {
        return;
    };
    let only = std::env::var("TMDS_RENDER_ONLY").unwrap_or_default();
    for size in [SMALL_PHONE, PHONE, LYING, TABLET, SMALL_TABLET, LOWEST] {
        if !only.is_empty() && only != size[0].to_string() {
            continue;
        }
        let mut a = App::new(&shared, size, &dir);
        crate::phone::has_no_mouse(&a.w.ctx);
        a.settle();
        a.look("01_start");
        a.add_the_game();
        a.look("02_game");
        a.click_if_there("OK");
        a.look("03_race");
        if a.w.find("Stadium A2").is_none() {
            a.press("Stadium A1");
        }
        a.look("04_list");
        a.press("Stadium A2");
        a.look("05_chosen");
        a.press("Overview");
        a.look("06_cameras");
        a.close();
        a.press("More");
        a.look("07_more");
        a.close();
        a.press("Details");
        a.look("08_details");
        a.press("Ghosts (3)");
        a.look("09_ghosts");
        a.press("Details");
        a.press("Tracks");
        a.look("10_views");
        a.close();
        a.press("Library");
        a.look("11_library");
        a.app.desk.page = crate::app::Page::Views;
        a.settle();
        a.call("playback.play", json!({ "go_behind": true }));
        for _ in 0..300 {
            a.frame();
        }
        a.look("12_playing");
        a.call("playback.pause", json!({}));
        a.settle();
        if a.w.sound_arrow().is_some() {
            a.sound_card();
            a.look("13_sound");
            a.sound_card();
        }
        crate::touch::set_used(&a.w.ctx, true);
        a.at_the_wheel();
        a.call("drive.hold", json!({ "accelerate": true }));
        a.call("drive.step", json!({ "steps": 420 }));
        a.settle();
        a.look("14_paused");
        a.press("Stop");
        a.look("15_stopped");
        a.call("drive.stop", json!({ "keep": true, "name": "Mine" }));
        a.settle();
        a.look("16_kept");
        a.click_if_there("OK");
        a.look("17_after");
        a.press("Edit");
        a.look("18_edit");
        a.press("Close");
        a.press("Save as video\u{2026}");
        if a.w.find("Save as video\u{2026}").is_none() {
            a.press("More");
            a.press("Save as video\u{2026}");
        }
        a.look("19_video");
        a.press("Close");
        a.press("Details");
        a.press("Ghosts (4)");
        a.look("20_against");
        a.press("Against: My best");
        a.look("21_rivals");
        a.close();
        a.press("Close");
        let is_phone = crate::phone::held(&a.w.ctx) != crate::phone::Held::No;
        a.press(if is_phone { "Stadium A2" } else { "List" });
        a.press("Stadium A1");
        a.hunt(1, 0);
        a.look("22_finish_rolls");
        for _ in 0..200 {
            a.frame();
        }
        a.look("23_finish_stored");
        a.press("Watch it");
        a.look("24_watched");
        if a.w.find("Checkpoints").is_none() && a.w.find("Ghosts (").is_none() {
            a.press("Details");
        }
        a.press("Track");
        a.reach("More options");
        a.press("More options");
        a.save_model();
    }
}

impl App<'_> {
    /// Drives to the finish by thumbs, as far as the app knows.
    fn hunt(&mut self, n: usize, lifts: usize) {
        crate::touch::set_used(&self.w.ctx, true);
        self.at_the_wheel();
        let done = {
            let shell = self.app.host.shell();
            let mut s = shell.session();
            crate::test_drive::to_the_line(&mut s, n, lifts)
        };
        assert!(done, "gets there");
        for _ in 0..3 {
            self.frame();
        }
    }

    fn reach(&mut self, text: &str) {
        let app = &mut self.app;
        let tab = self.w.find("Ghosts (").expect("the tabs").center();
        self.w.scroll_at(tab + egui::vec2(0.0, 90.0), text, |ui| {
            eframe::App::ui(app, ui, &mut eframe::Frame::_new_kittest());
        });
    }

    fn save_model(&mut self) {
        self.reach("Save as 3D model\u{2026}");
        self.press("Save as 3D model\u{2026}");
        self.look("25_3d_model");
        self.press("Save\u{2026}");
        self.settle();
        self.look("26_3d_saved");
        self.press("Close");
        let saved = crate::model_view::save_card::take_saved().pop();
        let Some((name, bytes)) = saved else {
            println!("no file");
            return;
        };
        let file = folder().join(name);
        std::fs::write(&file, bytes).expect("a file");
        self.app.loader.load_path(&self.w.ctx, file);
        let patience = Patience::new();
        while self.app.loader.is_busy() {
            self.frame();
            patience.check("the model");
        }
        self.settle();
        self.look("27_glb");
    }
}

impl App<'_> {
    /// Presses the last of these: what lies on top is painted last.
    fn press(&mut self, text: &str) {
        let all = self.w.places.iter().rev();
        let is_it = |t: &str| t.lines().next() == Some(text);
        let at = all
            .filter(|(t, _)| is_it(t.trim()))
            .map(|(_, r)| r.center());
        let Some(at) = at.clone().next() else {
            println!("no {text} at {}", self.w.size[0]);
            return;
        };
        let app = &mut self.app;
        self.w.click_at(at, |ui| {
            eframe::App::ui(app, ui, &mut eframe::Frame::_new_kittest());
        });
        self.settle();
    }

    /// Closes what has opened over the rest.
    fn close(&mut self) {
        let app = &mut self.app;
        egui::Popup::close_all(&self.w.ctx);
        self.w.frame(Vec::new(), |ui| {
            eframe::App::ui(app, ui, &mut eframe::Frame::_new_kittest());
        });
        self.settle();
    }

    /// A picture, and what is too small for a finger in it.
    fn look(&mut self, name: &str) {
        self.save(&format!("phone_{name}"));
        let window = egui::vec2(self.w.size[0] as f32, self.w.size[1] as f32);
        let window = egui::Rect::from_min_size(egui::Pos2::ZERO, window);
        let mut small: Vec<String> = Vec::new();
        self.w.ctx.viewport(|v| {
            for (_, all) in v.prev_pass.widgets.layers() {
                for w in all {
                    let at = w.interact_rect.intersect(window);
                    let is_seen = w.enabled
                        && w.sense.is_focusable()
                        && w.sense.senses_click()
                        && at.is_positive();
                    let least = at.width().min(at.height());
                    if is_seen && least < crate::phone::FINGER - 0.5 {
                        let mut texts = self.w.places.iter();
                        let text = texts.find(|(_, r)| at.expand(1.0).contains(r.center()));
                        let text = text.map_or("?", |(t, _)| t.lines().next().unwrap_or("?"));
                        small.push(format!("{text} {:.0}x{:.0}", at.width(), at.height()));
                    }
                }
            }
        });
        println!("SMALL {name} {}: {}", self.w.size[0], small.join(" | "));
    }
}

#[test]
#[ignore = "needs TMDS_ROM and TMDS_RENDER_DIR"]
fn write_app_review_renders() {
    let dir = folder();
    let Some(shared) = gpu("write_app_review_renders") else {
        return;
    };
    // Phones have a walk of their own, above.
    for size in [DESKTOP, LAPTOP] {
        let mut a = App::new(&shared, size, &dir);
        a.save("1_start");
        a.add_the_game();
        a.save("2_game");
        a.tell("2_game");
        a.click_if_there("OK");
        a.call(
            "ghosts.set",
            json!({ "ghosts": ["silver", "bronze"], "shown": true }),
        );
        a.call("playback.play", json!({ "go_behind": true }));
        for _ in 0..500 {
            a.frame();
        }
        a.save("3_playing");
        a.tell("3_playing");
        a.call("playback.pause", json!({}));
        a.settle();
        a.save("3_race");
        a.tell("3_race");
        a.click("1x");
        a.save("3_speeds");
        a.click("1x");
        a.sound_card();
        a.save("4_hear");
        a.click("See");
        a.save("4_see");
        a.sound_card();
        a.call(
            "lines.set",
            json!({ "shown": true, "part": "trail", "colour": { "by": "speed" } }),
        );
        a.settle();
        a.save("5_trails");
        a.at_the_wheel();
        a.call("drive.hold", json!({ "accelerate": true }));
        a.call("drive.step", json!({ "steps": 420 }));
        a.settle();
        a.save("6_drive");
        a.tell("6_drive");
        a.click("Keys");
        a.save("6_keys");
        a.click("Keys");
        a.call("physics.open", json!({}));
        a.call("physics.step", json!({ "steps": -30 }));
        a.settle();
        a.save("7_lab");
        a.call("physics.close", json!({}));
        a.call("drive.stop", json!({ "keep": true, "name": "Mine" }));
        a.settle();
        a.save("8_kept");
        a.tell("8_kept");
        a.click_if_there("OK");
        a.call("ghosts.set", json!({ "ghosts": "g1", "opacity": 0.5 }));
        a.click_if_there("Details");
        a.click_if_there("Ghosts (4)");
        a.save("9_list");
        // On a phone the list has all of the window.
        a.click_if_there("Details");
        a.call("playback.play", json!({}));
        for _ in 0..200 {
            a.frame();
        }
        a.save("9_own_playing");
        a.call("playback.pause", json!({}));
        a.click_if_there("Library");
        a.save("10_library");
        a.click_if_there("Sounds");
        a.click_if_there("Stadium race music");
        a.save("11_music");
    }
}
