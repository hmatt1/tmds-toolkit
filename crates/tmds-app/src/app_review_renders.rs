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

struct App<'g> {
    app: TmdsApp,
    w: Window,
    gpu: &'g Gpu,
    dir: std::path::PathBuf,
}

impl App<'_> {
    fn frame(&mut self) -> Duration {
        self.app.host.turn_by(&self.w.ctx, 1.0 / 60.0);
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

#[test]
#[ignore = "needs TMDS_ROM and TMDS_RENDER_DIR"]
fn write_app_review_renders() {
    let dir = folder();
    let Some(shared) = gpu("write_app_review_renders") else {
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
        a.settle();
        a.save("1_start");
        let rom = std::env::var_os("TMDS_ROM").expect("TMDS_ROM");
        a.app.loader.load_path(&a.w.ctx, rom.into());
        let patience = Patience::new();
        while a.app.source_views.is_empty() || a.app.loader.is_busy() {
            a.frame();
            patience.check("the game");
        }
        a.settle();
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
        a.call("build.close", json!({}));
        a.settle();
        a.click_if_there("List");
        a.save("c4_your_tracks");
    }
}
