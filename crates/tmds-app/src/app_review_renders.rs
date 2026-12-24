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

/// The switch for programs, and how it looks while one works here: joined, at the wheel, and after it has gone.
#[test]
#[ignore = "needs TMDS_ROM and TMDS_RENDER_DIR"]
fn write_programs_review_renders() {
    let dir = folder();
    let Some(shared) = gpu("write_programs_review_renders") else {
        return;
    };
    for size in [DESKTOP, LAPTOP] {
        let w = Window::new(Some(&shared), size);
        let mut cc = eframe::CreationContext::_new_kittest(w.ctx.clone());
        cc.wgpu_render_state.clone_from(&w.render_state);
        let mut a = App {
            app: TmdsApp::new(&cc, Library::new(Box::new(Memory::default()))),
            w,
            gpu: &shared,
            dir: dir.clone(),
        };
        let places = dir.join(format!("join-{}", size[0]));
        a.app.host.door.folder = Some(places.clone());
        let rom = std::env::var_os("TMDS_ROM").expect("TMDS_ROM");
        a.app.loader.load_path(&a.w.ctx, rom.into());
        let patience = Patience::new();
        while a.app.source_views.is_empty() || a.app.loader.is_busy() {
            a.frame();
            patience.check("the game");
        }
        a.settle();
        a.click_if_there("OK");
        a.save("programs_1_as_ever");
        a.click("Programs");
        a.save("programs_2_off");
        a.click("Let programs join");
        a.save("programs_3_on");
        let joins = std::thread::spawn(move || {
            tmds_rpc::join::Joined::new(&places, None, "Claude Code").expect("joins")
        });
        let patience = Patience::new();
        while !joins.is_finished() {
            a.frame();
            let ctx = a.w.ctx.clone();
            a.app.serve_programs(&ctx);
            patience.check("the program");
        }
        let mut program = joins.join().expect("no panic");
        let mut ask = |a: &mut App, name: &str, params: serde_json::Value| {
            use tmds_rpc::Calls;
            std::thread::scope(|threads| {
                let program = &mut program;
                let options = tmds_session::Options::default();
                let call = move || program.call(name, params, &options, &tmds_rpc::never);
                let answer = threads.spawn(call);
                let patience = Patience::new();
                while !answer.is_finished() {
                    a.frame();
                    let ctx = a.w.ctx.clone();
                    a.app.serve_programs(&ctx);
                    patience.check(name);
                }
                let answer = answer.join().expect("no panic");
                answer.unwrap_or_else(|e| panic!("{name}: {e}"));
            });
        };
        ask(&mut a, "tracks.open", json!({ "track": "sta/easy/0" }));
        ask(
            &mut a,
            "ghosts.set",
            json!({ "ghosts": "silver", "shown": true }),
        );
        ask(&mut a, "playback.set", json!({ "speed": 0.5 }));
        ask(&mut a, "lines.set", json!({ "shown": true }));
        a.settle();
        a.save("programs_4_joined");
        a.click("Programs");
        a.save("programs_5_line");
        ask(&mut a, "drive.start", json!({}));
        ask(&mut a, "drive.hold", json!({ "accelerate": true }));
        ask(&mut a, "drive.step", json!({ "steps": 420 }));
        a.settle();
        a.save("programs_6_drives");
        ask(
            &mut a,
            "drive.stop",
            json!({ "keep": true, "name": "By an assistant" }),
        );
        a.settle();
        a.save("programs_7_kept");
        // The person's own, which nobody else has, and a program takes it away.
        for (name, params) in [
            ("ghosts.set", json!({ "ghosts": "g1", "name": "My best" })),
            ("runs.add", json!({ "of": "g1" })),
        ] {
            let shell = a.app.host.shell();
            let done = shell
                .session()
                .call(tmds_session::Caller::Person, name, params);
            done.expect(name);
        }
        a.app.host.shell().session().take_on(1);
        ask(&mut a, "ghosts.remove", json!({ "ghosts": "g1" }));
        a.settle();
        a.save("programs_8_taken");
        a.click("Leave it so");
        a.save("programs_9_asked");
        a.click("Not now");
        ask(&mut a, "playback.play", json!({}));
        a.app.desk.page = Page::Library;
        // Not until everything is calm: it plays, and that would be its end.
        for _ in 0..4 {
            a.frame();
        }
        a.save("programs_10_unseen");
        a.click("Stop");
        a.save("programs_11_stopped");
        a.tell("programs_11_stopped");
    }
}
