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

    /// A frame in which this happens.
    fn with(&mut self, events: Vec<egui::Event>) {
        let app = &mut self.app;
        self.w.frame(events, |ui| {
            app.host.turn_by(ui.ctx(), 1.0 / 60.0);
            eframe::App::ui(app, ui, &mut eframe::Frame::_new_kittest());
        });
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

    /// Clicks, and does not wait until nothing moves.
    fn press(&mut self, text: &str) {
        let app = &mut self.app;
        self.w.click(text, |ui| {
            eframe::App::ui(app, ui, &mut eframe::Frame::_new_kittest());
        });
    }

    fn hold(&mut self, key: eframe::egui::Key, pressed: bool) {
        let event = eframe::egui::Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: eframe::egui::Modifiers::NONE,
        };
        let app = &mut self.app;
        self.w.frame(vec![event], |ui| {
            eframe::App::ui(app, ui, &mut eframe::Frame::_new_kittest());
        });
    }

    /// A finger comes down in the middle of this text, or is lifted there.
    fn finger(&mut self, text: &str, down: bool) {
        use eframe::egui::{Event, TouchDeviceId, TouchId, TouchPhase};
        let at = self.w.find(text).map(|r| r.center());
        let event = Event::Touch {
            device_id: TouchDeviceId(1),
            id: TouchId(1),
            phase: if down {
                TouchPhase::Start
            } else {
                TouchPhase::End
            },
            pos: at.unwrap_or_else(|| panic!("no {text}:\n{}", self.w.text)),
            force: None,
        };
        let app = &mut self.app;
        self.w.frame(vec![event], |ui| {
            eframe::App::ui(app, ui, &mut eframe::Frame::_new_kittest());
        });
    }

    /// The step of whoever drives, once the race has begun.
    fn step(&self) -> Option<i64> {
        let session = self.app.host.shell().session();
        let w = session.state().drive.wheel()?;
        w.has_begun().then(|| w.step_now())
    }

    fn until(&mut self, is_so: impl Fn(&Self) -> bool) {
        let patience = Patience::new();
        while !is_so(self) {
            self.frame();
            patience.check("what is waited for");
        }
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

    fn click_at(&mut self, at: eframe::egui::Pos2) {
        let app = &mut self.app;
        self.w.click_at(at, |ui| {
            eframe::App::ui(app, ui, &mut eframe::Frame::_new_kittest());
        });
        self.settle();
    }

    /// Puts the block down that is in the hand.
    fn put(&mut self, is_phone: bool) {
        for _ in 0..25 {
            self.frame();
        }
        if is_phone {
            return self.click("Put it here");
        }
        // Not far from where the road goes on, which is about the middle.
        let [w, h] = self.w.size.map(|v| v as f32);
        self.click_at(eframe::egui::pos2(334.0 + (w - 334.0) / 2.0, h / 2.0));
    }

    /// Builds on by itself: `which` of the blocks that fit, for each step.
    fn grow(&mut self, steps: usize, which: impl Fn(usize, &[serde_json::Value]) -> usize) {
        self.settle();
        for i in 0..steps {
            let ask = |a: &Self, name: &str, params| {
                let mut session = a.app.host.shell().session();
                session
                    .call(Caller::Person, name, params)
                    .unwrap_or_else(|e| panic!("{name}: {e}"))
            };
            let ends = ask(self, "build.ends", json!({}));
            let Some(end) = ends["ends"].as_array().and_then(|e| e.last()) else {
                return;
            };
            let end = json!({ "cell": end["cell"], "side": end["side"] });
            let fits = ask(self, "build.fits", json!({ "end": end, "limit": 60 }));
            let fits = fits["fits"].as_array().cloned().unwrap_or_default();
            let Some(f) = fits.get(which(i, &fits)) else {
                return;
            };
            let way = &f["ways"][0];
            let block =
                json!({ "block": f["block"], "cell": way["cell"], "rotation": way["rotation"] });
            self.call("build.place", json!({ "blocks": [block] }));
            self.frame();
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
        let button = if size == PHONE {
            "Video"
        } else {
            "Save as video"
        };
        a.click(button);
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

/// The way to a race on a phone, upright and on its side.
#[test]
#[ignore = "needs TMDS_ROM and TMDS_RENDER_DIR"]
fn write_phone_review_renders() {
    let dir = folder();
    let Some(shared) = gpu("write_phone_review_renders") else {
        return;
    };
    for size in [PHONE, LYING] {
        let mut a = App::new(&shared, size, &dir);
        a.save("phone_1_start");
        a.add_the_game();
        a.save("phone_2_game");
        a.click_if_there("OK");
        a.save("phone_3_race");
        a.tell("phone_3_race");
        a.click_if_there("List");
        a.save("phone_4_list");
        a.click_if_there("Stadium A2");
        a.save("phone_5_chosen");
        // As if the button had been touched.
        crate::touch::set_used(&a.w.ctx, true);
        a.at_the_wheel();
        for _ in 0..30 {
            a.frame();
        }
        a.save("phone_6_countdown");
        let [w, h] = size.map(|v| v as f32);
        let whole = egui::Rect::from_min_max(egui::pos2(8.0, 8.0), egui::pos2(w - 8.0, h - 8.0));
        let layout = crate::touch::Layout::of(whole);
        let at = |part| {
            let place = layout.parts.iter().find(|(p, _)| *p == part);
            place.expect("there").1.center()
        };
        let touch = |id, pos| egui::Event::Touch {
            device_id: egui::TouchDeviceId(0),
            id: egui::TouchId(id),
            phase: egui::TouchPhase::Start,
            pos,
            force: None,
        };
        use crate::touch::Part;
        a.with(vec![touch(1, at(Part::Gas))]);
        for _ in 0..420 {
            a.frame();
        }
        let left = at(Part::Steer) - egui::vec2(40.0, 0.0);
        a.with(vec![touch(2, left)]);
        for _ in 0..12 {
            a.frame();
        }
        a.save("phone_7_driving");
        a.tell("phone_7_driving");
        a.with(vec![touch(3, at(Part::Button(tmds_session::Does::Pause)))]);
        a.settle();
        a.save("phone_8_paused");
        a.click_if_there("Stop");
        a.save("phone_9_stopped");
    }
}

#[test]
#[ignore = "needs TMDS_ROM and TMDS_RENDER_DIR"]
fn write_app_review_renders() {
    let dir = folder();
    let Some(shared) = gpu("write_app_review_renders") else {
        return;
    };
    for size in [DESKTOP, LAPTOP, PHONE] {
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

/// Building and driving with fingers, upright and on its side.
#[test]
#[ignore = "needs TMDS_ROM and TMDS_RENDER_DIR"]
fn write_builder_touch_review_renders() {
    let dir = folder();
    let Some(shared) = gpu("write_builder_touch_review_renders") else {
        return;
    };
    for (size, name) in [(PHONE, "upright"), ([844, 390], "lying")] {
        let w = Window::new(Some(&shared), size);
        let mut cc = eframe::CreationContext::_new_kittest(w.ctx.clone());
        cc.wgpu_render_state.clone_from(&w.render_state);
        let mut a = App {
            app: TmdsApp::new(&cc, Library::new(Box::new(Memory::default()))),
            w,
            gpu: &shared,
            dir: dir.clone(),
        };
        let rom = std::env::var_os("TMDS_ROM").expect("TMDS_ROM");
        a.app.loader.load_path(&a.w.ctx, rom.into());
        let patience = Patience::new();
        while a.app.source_views.is_empty() || a.app.loader.is_busy() {
            a.frame();
            patience.check("the game");
        }
        a.settle();
        a.click_if_there("OK");
        a.call(
            "build.new",
            json!({ "environment": "stadium", "open": true }),
        );
        a.settle();
        a.finger("Fits here", true);
        a.finger("Fits here", false);
        a.settle();
        a.save(&format!("f0_{name}_building"));
        a.grow(3, |_, fits| {
            let is_straight = |f: &serde_json::Value| f["block"] == "sta/0x02";
            fits.iter().position(is_straight).unwrap_or(0)
        });
        a.grow(1, |_, fits| {
            let is_finish = |f: &serde_json::Value| f["block"] == "sta/0x07";
            fits.iter().position(is_finish).unwrap_or(0)
        });
        a.settle();
        a.finger("Test drive", true);
        a.finger("Test drive", false);
        a.press("Test drive");
        a.until(|a| a.step() >= Some(-100));
        a.finger("Gas", true);
        a.until(|a| a.step() >= Some(60));
        a.save(&format!("f1_{name}_driving"));
        a.until(|a| a.w.text.contains("Drive again"));
        a.finger("Gas", false);
        for _ in 0..40 {
            a.frame();
        }
        a.save(&format!("f2_{name}_finish"));
        // From the middle of it: what counts there and what leads back, without the keys.
        a.press("Back to building");
        a.settle();
        a.click_at(eframe::egui::pos2(
            size[0] as f32 * 0.5,
            size[1] as f32 * 0.45,
        ));
        a.settle();
        a.tell("f3");
        if a.w.find("Drive from here").is_some() {
            a.finger("Drive from here", true);
            a.finger("Drive from here", false);
            a.press("Drive from here");
            a.until(|a| a.step() >= Some(40));
            a.finger("Gas", true);
            a.finger("Gas", false);
            a.save(&format!("f3_{name}_from_here"));
        }
    }
}

/// The builder: from nothing to a track with a start, a curve and a finish, and what is seen on the way.
#[test]
#[ignore = "needs TMDS_ROM and TMDS_RENDER_DIR"]
fn write_builder_review_renders() {
    let dir = folder();
    let Some(shared) = gpu("write_builder_review_renders") else {
        return;
    };
    for size in [DESKTOP, LAPTOP, PHONE] {
        let w = Window::new(Some(&shared), size);
        let mut cc = eframe::CreationContext::_new_kittest(w.ctx.clone());
        cc.wgpu_render_state.clone_from(&w.render_state);
        let mut a = App {
            app: TmdsApp::new(&cc, Library::new(Box::new(Memory::default()))),
            w,
            gpu: &shared,
            dir: dir.clone(),
        };
        let rom = std::env::var_os("TMDS_ROM").expect("TMDS_ROM");
        a.app.loader.load_path(&a.w.ctx, rom.into());
        let patience = Patience::new();
        while a.app.source_views.is_empty() || a.app.loader.is_busy() {
            a.frame();
            patience.check("the game");
        }
        a.settle();
        a.click_if_there("OK");
        let is_phone = size == PHONE;
        if is_phone {
            a.click("List");
        }
        a.save("b0_list");
        a.click("Build a track");
        a.save("b1_new");
        a.tell("b1_new");
        a.put(is_phone);
        a.put(is_phone);
        a.save("b2_two");
        a.click("Tight curve");
        a.save("b3_other");
        a.put(is_phone);
        a.put(is_phone);
        a.save("b4_curve");
        a.click("Show finish blocks");
        a.save("b5_finish");
        a.put(is_phone);
        a.save("b6_done");
        a.tell("b6_done");
        a.press("Test drive");
        a.until(|a| a.step() >= Some(-100));
        a.save("d0_countdown");
        a.hold(eframe::egui::Key::ArrowUp, true);
        a.until(|a| a.step() >= Some(60));
        a.save("d1_driving");
        // It may need somebody who steers: then there is only the way back.
        a.until(|a| a.w.text.contains("Drive again") || a.step() >= Some(1500));
        a.save("d2_finish");
        a.hold(eframe::egui::Key::ArrowUp, false);
        a.click("Back to building");
        a.settle();
        a.save("d3_back");
        a.click("View");
        a.save("b7_view");
        a.click("Show all of it");
        a.click_at(eframe::egui::pos2(size[0] as f32 - 60.0, 330.0));
        a.save("b8_all");
        a.click("More");
        a.save("b9_more");
        a.click("More");
        for (env, name) in [("desert", "c1_desert"), ("rally", "c2_rally")] {
            a.call("build.new", json!({ "environment": env, "open": true }));
            a.grow(7, |i, fits| if i % 3 == 1 { fits.len() / 2 } else { 1 });
            a.settle();
            a.click("View");
            a.click("Show all of it");
            a.click_at(eframe::egui::pos2(size[0] as f32 - 60.0, 330.0));
            a.save(name);
        }
        // As high as it goes.
        a.call(
            "build.new",
            json!({ "environment": "stadium", "open": true }),
        );
        let top = |f: &serde_json::Value| f["ways"][0]["cell"][1].as_u64().unwrap_or(0);
        a.grow(24, |_, fits| {
            let highest = fits.iter().map(top).max();
            let steep = fits.iter().position(|f| f["block"] == "sta/0x05");
            let up = fits.iter().position(|f| Some(top(f)) == highest);
            steep.or(up).unwrap_or(0)
        });
        a.settle();
        a.click("View");
        a.click("Show all of it");
        a.click_at(eframe::egui::pos2(size[0] as f32 - 60.0, 330.0));
        a.save("c3_tall");
        // Over the end of the road.
        a.call(
            "build.new",
            json!({ "environment": "stadium", "open": true }),
        );
        a.grow(4, |_, fits| {
            let is_straight = |f: &serde_json::Value| f["block"] == "sta/0x02";
            fits.iter().position(is_straight).unwrap_or(0)
        });
        a.settle();
        a.press("Test drive");
        a.hold(eframe::egui::Key::ArrowUp, true);
        a.until(|a| a.step() >= Some(330));
        a.hold(eframe::egui::Key::ArrowUp, false);
        a.click("Back to building");
        a.settle();
        a.save("d4_left_the_road");
        a.call("build.close", json!({}));
        a.settle();
        if a.w.find("Your tracks (").is_none() {
            a.click("List");
        }
        a.click("Your tracks (");
        a.save("c4_your_tracks");
        // Beside two from a save, which is made up.
        let mut image = crate::test_saves::Image::default();
        for (slot, name) in [(0, "BIG JUMP"), (4, "NIGHT RUN")] {
            let mut p = crate::test_saves::Packed::roads(6 + slot);
            p.track_name = crate::test_saves::name(name);
            image.save(slot.into(), &p.pack());
        }
        let file = a.dir.join("made up.sav");
        std::fs::write(&file, image.build()).expect("writes");
        a.app.loader.load_path(&a.w.ctx, file);
        a.settle();
        if a.w.find("Your tracks (").is_none() {
            a.click("List");
        }
        a.save("c5_with_a_save");
        let layout = {
            let session = a.app.host.shell().session();
            let s = session.state();
            let kit = s.building.kit().expect("the game");
            let (number, track) = s.doc.all_built().last().expect("a track");
            let record = s.building.record(number).expect("its record");
            kit.packed(track, record).expect("packs").identity()
        };
        for v in &mut a.app.source_views {
            v.open_track(layout.expect("a layout"));
        }
        a.settle();
        a.save("c6_shown");
        if size == PHONE {
            a.click("Details");
            a.save("c7_shown_info");
        }
        // A track of the game, a copy of it, and a block of that which is being moved.
        let race = tmds_core::tracks::TrackSource::parse("des/practice/2").expect("a race");
        for v in &mut a.app.source_views {
            v.open_track(race);
        }
        a.settle();
        if a.w.find("Build on this track").is_none() {
            a.click("Details");
        }
        a.save("g0_of_the_game");
        a.click("Build on this track");
        a.settle();
        a.save("g1_copy");
        let middle = eframe::egui::pos2(size[0] as f32 * 0.5, size[1] as f32 * 0.45);
        a.click_at(middle);
        a.settle();
        a.save("g2_chosen");
        if a.w.find("Drive from here").is_some() {
            a.press("Drive from here");
            a.until(|a| a.step() >= Some(40));
            a.save("g5_from_here");
            a.press("Back to building");
            a.settle();
        }
        if a.w.find("Move").is_some() {
            a.click("Move");
            let app = &mut a.app;
            let to = middle + eframe::egui::vec2(60.0, 50.0);
            for _ in 0..3 {
                let there = eframe::egui::Event::PointerMoved(to);
                a.w.frame(vec![there], |ui| {
                    eframe::App::ui(app, ui, &mut eframe::Frame::_new_kittest());
                });
            }
            a.settle();
            a.save("g3_moved");
        }
        a.click("More");
        a.save("g4_more");
        a.click("More");
        if size != DESKTOP {
            continue;
        }
        // For the README.
        a.call(
            "build.new",
            json!({ "environment": "stadium", "open": true, "name": "My first track" }),
        );
        let way = [0x02, 0x0c, 0x02, 0x18, 0x0f, 0x02, 0x0c, 0x08, 0x02];
        a.grow(way.len(), |i, fits| {
            let is_it = |f: &serde_json::Value| f["block"] == format!("sta/0x{:02x}", way[i]);
            fits.iter().position(is_it).unwrap_or(0)
        });
        a.settle();
        a.click("View");
        a.click("Show all of it");
        a.click_at(eframe::egui::pos2(size[0] as f32 - 60.0, 330.0));
        let middle = eframe::egui::pos2(1150.0, 380.0);
        for _ in 0..3 {
            let wheel = eframe::egui::Event::MouseWheel {
                unit: eframe::egui::MouseWheelUnit::Point,
                delta: eframe::egui::vec2(0.0, 60.0),
                phase: eframe::egui::TouchPhase::Move,
                source: eframe::egui::MouseWheelSource::Wheel,
                modifiers: eframe::egui::Modifiers::NONE,
            };
            let events = vec![eframe::egui::Event::PointerMoved(middle), wheel];
            let app = &mut a.app;
            a.w.frame(events, |ui| {
                eframe::App::ui(app, ui, &mut eframe::Frame::_new_kittest());
            });
        }
        a.settle();
        a.save("e0_readme");
        let arrow = a.w.sound_arrow().expect("the arrow");
        a.click_at(arrow);
        a.save("e1_sound");
    }
}
